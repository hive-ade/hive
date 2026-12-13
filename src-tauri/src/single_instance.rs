//! The app's single instance on macOS (17.18, R32.5.6): a second launch hands its working folder
//! and arguments to the running app, which brings its window up, and ends. It replaces
//! `tauri-plugin-single-instance` there, whose socket was `/tmp/<identifier>_si.sock` with the
//! umask's mode, so another local account could bind it first and stop Hive from starting.
//!
//! - The socket is [`SOCKET`] in `<the user's temporary folder>/<identifier>`: the folder made
//!   0700 (a link, a file, another user's folder or one others can open is refused), the
//!   socket 0600.
//! - Each end checks the other's uid ([`Credentials`]): a launch gives way only to a running app
//!   of its own user, and the running app reads only its own user's launches.
//! - A launch's message is at most [`LIMIT`] bytes, read whole within [`WAIT`].
//! - Anything else at the socket's path (a socket an app that crashed left) is replaced.
//!
//! Unix, so Linux tests it too; only macOS uses it (Linux keeps the plugin's D-Bus name and
//! Windows its mutex). The OS's answers, `getpeereid` and the user's temporary folder, are in
//! `crate::macos`.

use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, Runtime};

/// The most a launch hands over (its working folder and arguments; the rest is cut).
pub const LIMIT: usize = 4096;
/// How long each end waits for the other: the launch for the running app to read it, the
/// running app for a launch's message.
pub const WAIT: Duration = Duration::from_secs(2);
/// The socket's name in the app's folder.
pub const SOCKET: &str = "si.sock";

/// Who is at each end of the socket.
pub trait Credentials: Send + 'static {
    /// This process's effective uid.
    fn me(&self) -> u32;
    /// The effective uid of the process at the other end of `stream`.
    fn peer(&self, stream: &UnixStream) -> io::Result<u32>;
}

/// What a second launch handed over: its working folder and its arguments (the program first),
/// not valid UTF-8 parts as U+FFFD.
#[derive(Debug, PartialEq, Eq)]
pub struct Launch {
    pub cwd: String,
    pub args: Vec<String>,
}

/// A launch's message, as the plugin sent it: the working folder, two NULs, then the arguments
/// separated by one.
pub fn message(cwd: &str, args: &[String]) -> Vec<u8> {
    format!("{cwd}\0\0{}", args.join("\0")).into_bytes()
}

/// The launch a message tells ([`message`]); one without two NULs is all working folder.
pub fn launch(bytes: &[u8]) -> Launch {
    let text = String::from_utf8_lossy(bytes);
    let (cwd, args) = text.split_once("\0\0").unwrap_or((&text, ""));
    Launch {
        cwd: cwd.to_owned(),
        args: args.split('\0').map(String::from).collect(),
    }
}

/// A file's identity, (device, inode): a file put back at the same path is another file.
fn id(meta: &std::fs::Metadata) -> (u64, u64) {
    (meta.dev(), meta.ino())
}

/// The running instance's hold on its socket: dropped, it removes the socket, unless another
/// file is there now. Tauri drops it on exit and before a restart (the app's resources table),
/// so the restarted app does not hand over to the one ending.
pub struct Lock {
    path: PathBuf,
    id: (u64, u64),
}

impl Drop for Lock {
    fn drop(&mut self) {
        let ours = std::fs::symlink_metadata(&self.path).is_ok_and(|meta| id(&meta) == self.id);
        if ours {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

impl tauri::Resource for Lock {}

/// How a launch went.
pub enum Claim {
    /// Another instance of this user runs and has this launch's message: this one ends.
    Forwarded,
    /// This one is the instance: it serves later launches for as long as the process runs, and
    /// holds its socket for as long as the lock lives.
    Running(Lock),
}

/// Hands `message` to the instance listening in `folder`, or becomes it: then each later launch
/// of this user runs `launched`, on a thread of its own. Fails when `folder` is not a private
/// folder of ours or the socket cannot be bound: the app then runs without a single instance.
///
/// Whatever is at the socket's path and is not a running app of this user's is replaced, and
/// this launch never writes to it: nothing (a socket an app that crashed left, nobody
/// listening), a socket of another user's or whose owner cannot be told (only root can make one
/// in a private folder), or any other file. Only this user can write in the folder.
pub fn claim<C: Credentials>(
    folder: &Path,
    credentials: C,
    message: &[u8],
    launched: impl FnMut(Launch) + Send + 'static,
) -> io::Result<Claim> {
    private_folder(folder, credentials.me())?;
    let path = folder.join(SOCKET);
    if let Ok(stream) = UnixStream::connect(&path) {
        if ours(&credentials, &stream) {
            hand_over(&stream, message)?;
            return Ok(Claim::Forwarded);
        }
    }
    let (listener, lock) = bind(&path)?;
    let serving = move || serve(&listener, &credentials, launched);
    std::thread::Builder::new()
        .name("single-instance".to_owned())
        .spawn(serving)?;
    Ok(Claim::Running(lock))
}

/// Whether the process at the other end of `stream` is this user's.
fn ours<C: Credentials>(credentials: &C, stream: &UnixStream) -> bool {
    credentials
        .peer(stream)
        .is_ok_and(|uid| uid == credentials.me())
}

/// Makes `folder` (its parent must exist) only this user can open, and refuses one that is
/// not: a link, a file, another user's, or one others may open.
fn private_folder(folder: &Path, me: u32) -> io::Result<()> {
    if let Err(err) = std::fs::DirBuilder::new().mode(0o700).create(folder) {
        if err.kind() != io::ErrorKind::AlreadyExists {
            return Err(err);
        }
    }
    let meta = std::fs::symlink_metadata(folder)?;
    if !meta.is_dir() || meta.uid() != me || meta.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "refusing {}: not a folder of yours that only you can open",
                folder.display()
            ),
        ));
    }
    Ok(())
}

/// Sends the running app `message`, cut at [`LIMIT`], then waits (at most [`WAIT`]) for it to
/// close: macOS no longer tells the uid of a process that closed its end, which the running app
/// checks first.
fn hand_over(mut stream: &UnixStream, message: &[u8]) -> io::Result<()> {
    stream.set_write_timeout(Some(WAIT))?;
    stream.write_all(&message[..message.len().min(LIMIT)])?;
    // Sent: past here the running app may have closed already (it reads at most `LIMIT`).
    let _ = stream.shutdown(Shutdown::Write);
    let _ = stream.set_read_timeout(Some(WAIT));
    let _ = stream.read(&mut [0; 1]);
    Ok(())
}

/// Binds the socket at `path` (in a private folder: replacing what is there), 0600.
fn bind(path: &Path) -> io::Result<(UnixListener, Lock)> {
    // A stale socket: removed. Anything that cannot be makes the bind fail.
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    let lock = Lock {
        path: path.to_owned(),
        id: id(&std::fs::symlink_metadata(path)?),
    };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok((listener, lock))
}

/// Runs `launched` for each launch of this user that connects, one at a time.
fn serve<C: Credentials>(
    listener: &UnixListener,
    credentials: &C,
    mut launched: impl FnMut(Launch),
) {
    for stream in listener.incoming() {
        if let Some(bytes) = stream.ok().and_then(|stream| read(credentials, stream)) {
            launched(launch(&bytes));
        }
    }
}

/// What a launch sent: at most [`LIMIT`] bytes, all read within [`WAIT`] of its connection
/// being taken; none from another user, past the wait, or when reading fails. The connection is
/// closed before the launch is acted on.
fn read<C: Credentials>(credentials: &C, stream: UnixStream) -> Option<Vec<u8>> {
    if !ours(credentials, &stream) {
        return None;
    }
    let mut within = Within {
        stream: &stream,
        until: Instant::now() + WAIT,
    };
    let mut bytes = Vec::new();
    (&mut within)
        .take(LIMIT as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

/// A launch's connection read until a deadline, for all its reads together: one sending a byte
/// now and then never holds the running app past it.
struct Within<'a> {
    stream: &'a UnixStream,
    until: Instant,
}

impl Read for Within<'_> {
    /// Fails once the deadline is past: a timeout of zero is refused.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(buf)
    }
}

/// This launch's message: its working folder and arguments, not valid UTF-8 parts as U+FFFD.
fn this_launch() -> Vec<u8> {
    let cwd = std::env::current_dir().unwrap_or_default();
    let args: Vec<String> = std::env::args_os()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    message(&cwd.to_string_lossy(), &args)
}

/// The single instance as a Tauri plugin, the first one registered so that a second launch ends
/// before anything else starts: the socket in `temp` (the user's temporary folder) under the
/// app's identifier; `exit` ends a launch that handed over, and `launched` runs in the running
/// app for each later launch, with its arguments and working folder (as the plugin's callback).
/// Without `temp`, or when the claim fails, the app runs on without a single instance.
pub fn init<R: Runtime, C: Credentials>(
    temp: Option<PathBuf>,
    credentials: C,
    exit: impl FnOnce() + Send + 'static,
    launched: impl Fn(&AppHandle<R>, Vec<String>, String) + Send + Sync + 'static,
) -> TauriPlugin<R> {
    tauri::plugin::Builder::new("single-instance")
        .setup(move |app, _| {
            let Some(temp) = temp else {
                eprintln!("hive-app: no temporary folder of the user's: a second launch opens another Hive");
                return Ok(());
            };
            let folder = temp.join(&app.config().identifier);
            let handle = app.clone();
            let on_launch = move |launch: Launch| launched(&handle, launch.args, launch.cwd);
            match claim(&folder, credentials, &this_launch(), on_launch) {
                Ok(Claim::Forwarded) => exit(),
                Ok(Claim::Running(lock)) => {
                    app.resources_table().add(lock);
                }
                Err(err) => eprintln!(
                    "hive-app: no single instance, a second launch opens another Hive ({}: {err})",
                    folder.display()
                ),
            }
            Ok(())
        })
        .build()
}

/// Tests' `launched`: each launch sent to the receiver. One closure for every test (a closure
/// written in each, some never called, would count as lines no test runs).
#[cfg(test)]
pub(crate) fn launches() -> (
    impl FnMut(Launch) + Send + 'static,
    std::sync::mpsc::Receiver<Launch>,
) {
    let (tx, rx) = std::sync::mpsc::channel();
    let send = move |launch| {
        let _ = tx.send(launch);
    };
    (send, rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::sync::mpsc::{channel, Receiver};
    use std::sync::{Arc, Mutex};
    use tauri::test::{mock_builder, mock_context, noop_assets};

    /// How long a test waits for the listening thread.
    const PATIENCE: Duration = Duration::from_secs(10);
    /// This process's uid as the fakes tell it.
    const ME: u32 = 501;

    /// Uids held in memory: `me`, and for each `peer` the next answer queued (`None` an
    /// error), then `me` once none is left.
    struct Ids {
        me: u32,
        peers: Mutex<VecDeque<Option<u32>>>,
    }

    impl Ids {
        fn ours() -> Self {
            Self::with(ME, [])
        }

        fn with<const N: usize>(me: u32, peers: [Option<u32>; N]) -> Self {
            Self {
                me,
                peers: Mutex::new(peers.into()),
            }
        }
    }

    impl Credentials for Ids {
        fn me(&self) -> u32 {
            self.me
        }

        fn peer(&self, _: &UnixStream) -> io::Result<u32> {
            match self.peers.lock().unwrap().pop_front() {
                Some(Some(uid)) => Ok(uid),
                Some(None) => Err(io::Error::other("no peer")),
                None => Ok(self.me),
            }
        }
    }

    /// The real uid, for the folders the tests make: the fakes' `me` for the checks on them.
    fn real_uid(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().uid()
    }

    /// The app's folder in a fresh scratch folder, not made yet.
    fn folder(name: &str) -> PathBuf {
        crate::tests::scratch(&format!("si-{name}")).join("app")
    }

    fn mode(path: &Path) -> u32 {
        std::fs::symlink_metadata(path).unwrap().mode() & 0o777
    }

    /// A first instance in `folder` whose launches arrive on the receiver.
    fn first(folder: &Path, ids: Ids) -> (Lock, Receiver<Launch>) {
        let (launched, rx) = launches();
        let claimed = claim(folder, ids, b"first", launched);
        (running(claimed.unwrap()).unwrap(), rx)
    }

    /// The lock of a launch that became the instance; none for one that handed over.
    fn running(claim: Claim) -> Option<Lock> {
        match claim {
            Claim::Running(lock) => Some(lock),
            Claim::Forwarded => None,
        }
    }

    /// Ids whose `me` is the real owner of the scratch folders.
    fn real(folder: &Path, peers: impl IntoIterator<Item = Option<u32>>) -> Ids {
        let parent = folder.parent().unwrap();
        Ids {
            me: real_uid(parent),
            peers: Mutex::new(peers.into_iter().collect()),
        }
    }

    /// Sends `bytes` as a launch would and waits for the running app to close (which may
    /// refuse it before reading: then writing or reading fails).
    fn send_raw(path: &Path, bytes: &[u8]) {
        let mut stream = UnixStream::connect(path).unwrap();
        let _ = stream.write_all(bytes);
        let _ = stream.shutdown(Shutdown::Write);
        let _ = stream.read_to_end(&mut Vec::new());
    }

    #[test]
    fn a_message_carries_the_folder_and_the_arguments_back() {
        let args = vec![
            "/A/Hive.app/hive-app".to_owned(),
            "--x".to_owned(),
            "é".to_owned(),
        ];
        let bytes = message("/w d", &args);
        assert_eq!(bytes, b"/w d\0\0/A/Hive.app/hive-app\0--x\0\xc3\xa9");
        assert_eq!(
            launch(&bytes),
            Launch {
                cwd: "/w d".to_owned(),
                args
            }
        );
        // No two NULs: all working folder, and one empty argument (as the plugin read it).
        assert_eq!(
            launch(b"/w\0a"),
            Launch {
                cwd: "/w\0a".to_owned(),
                args: vec![String::new()]
            }
        );
        // Not UTF-8, or cut in the middle of a character: U+FFFD.
        assert_eq!(launch(b"/\xff\0\0a\xc3").cwd, "/\u{fffd}");
        assert_eq!(launch(b"/\xff\0\0a\xc3").args, ["a\u{fffd}"]);
    }

    #[test]
    fn the_first_launch_binds_a_private_socket_in_a_private_folder() {
        let folder = folder("modes");
        let (_lock, _rx) = first(&folder, real(&folder, []));
        assert_eq!(mode(&folder), 0o700);
        let socket = folder.join(SOCKET);
        use std::os::unix::fs::FileTypeExt;
        assert!(std::fs::symlink_metadata(&socket)
            .unwrap()
            .file_type()
            .is_socket());
        assert_eq!(mode(&socket), 0o600);
    }

    #[test]
    fn a_second_launch_hands_over_and_the_first_gets_it() {
        let folder = folder("second");
        let (_lock, rx) = first(&folder, real(&folder, []));
        let args = ["hive-app".to_owned(), "--y".to_owned()];
        let second = claim(
            &folder,
            real(&folder, []),
            &message("/b", &args),
            launches().0,
        );
        assert!(running(second.unwrap()).is_none());
        let got = rx.recv_timeout(PATIENCE).unwrap();
        assert_eq!(got.cwd, "/b");
        assert_eq!(got.args, args);
        // And the next one too.
        send_raw(&folder.join(SOCKET), &message("/c", &[]));
        assert_eq!(rx.recv_timeout(PATIENCE).unwrap().cwd, "/c");
    }

    #[test]
    fn an_oversized_message_is_cut_at_the_limit() {
        let folder = folder("limit");
        let (_lock, rx) = first(&folder, real(&folder, []));
        // Sent raw, past the limit: the running app reads only the limit and closes.
        let path = folder.join(SOCKET);
        let mut stream = UnixStream::connect(&path).unwrap();
        let _ = stream.write_all(&vec![b'a'; LIMIT + 100]);
        let got = rx.recv_timeout(PATIENCE).unwrap();
        assert_eq!(got.cwd.len(), LIMIT);
        drop(stream);
        // A launch with more than the limit to say still hands over, cut.
        let long = vec!["b".repeat(64 * 1024)];
        let second = claim(
            &folder,
            real(&folder, []),
            &message("/d", &long),
            launches().0,
        );
        assert!(running(second.unwrap()).is_none());
        let got = rx.recv_timeout(PATIENCE).unwrap();
        assert_eq!(got.cwd, "/d");
        assert_eq!(got.args[0].len(), LIMIT - "/d\0\0".len());
    }

    #[test]
    fn a_launch_of_another_user_is_not_read() {
        let folder = folder("foreign-peer");
        // The first connection is another user's, the second fails to tell, the third is ours.
        let me = real_uid(folder.parent().unwrap());
        let (_lock, rx) = first(&folder, real(&folder, [Some(me + 7), None]));
        let path = folder.join(SOCKET);
        send_raw(&path, &message("/foreign", &[]));
        send_raw(&path, &message("/unknown", &[]));
        send_raw(&path, &message("/ours", &[]));
        assert_eq!(rx.recv_timeout(PATIENCE).unwrap().cwd, "/ours");
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_silent_launch_holds_the_running_app_at_most_the_wait() {
        let folder = folder("silent");
        let (_lock, rx) = first(&folder, real(&folder, []));
        let path = folder.join(SOCKET);
        // Connected, never writes nor closes: after `WAIT` the next launch is read.
        let _silent = UnixStream::connect(&path).unwrap();
        send_raw(&path, &message("/after", &[]));
        assert_eq!(rx.recv_timeout(PATIENCE).unwrap().cwd, "/after");
    }

    #[test]
    fn a_launch_that_trickles_its_message_is_refused_past_the_wait() {
        let folder = folder("trickle");
        let (_lock, rx) = first(&folder, real(&folder, []));
        let path = folder.join(SOCKET);
        // One byte well within the wait each time, for longer than the wait in all: a limit per
        // read would hold the running app for as long as it keeps sending.
        let mut slow = UnixStream::connect(&path).unwrap();
        let trickling = std::thread::spawn(move || {
            for byte in b"/slow".iter().cycle().take(12) {
                if slow.write_all(&[*byte]).is_err() {
                    break;
                }
                std::thread::sleep(WAIT / 4);
            }
        });
        // Read once the slow one is given up, before it is done: it never arrives.
        send_raw(&path, &message("/after", &[]));
        let got = rx.recv_timeout(PATIENCE).unwrap();
        assert_eq!(got.cwd, "/after");
        assert!(rx.try_recv().is_err());
        trickling.join().unwrap();
    }

    /// Ids whose `peer` answers this user once `told` says so: a launch that connected to a
    /// running app gone (as it took the connection) before it hands over.
    struct Late {
        me: u32,
        told: std::sync::mpsc::Receiver<()>,
    }

    impl Credentials for Late {
        fn me(&self) -> u32 {
            self.me
        }

        fn peer(&self, _: &UnixStream) -> io::Result<u32> {
            let _ = self.told.recv_timeout(PATIENCE);
            Ok(self.me)
        }
    }

    #[test]
    fn a_launch_whose_running_app_is_gone_before_it_hands_over_runs_alone() {
        let folder = folder("gone");
        std::fs::create_dir(&folder).unwrap();
        std::fs::set_permissions(&folder, PermissionsExt::from_mode(0o700)).unwrap();
        let path = folder.join(SOCKET);
        let running = UnixListener::bind(&path).unwrap();
        let (tell, told) = channel();
        // The running app takes the connection and ends before the launch writes.
        let ending = std::thread::spawn(move || {
            drop(running.accept().unwrap());
            drop(running);
            tell.send(()).unwrap();
        });
        let late = Late {
            me: real_uid(&folder),
            told,
        };
        // Refused on its closed end: EINVAL from macOS setting its timeout, EPIPE writing there.
        let claimed = claim(&folder, late, &message("/late", &[]), launches().0);
        assert!(claimed.is_err());
        ending.join().unwrap();
        // The app then runs without a single instance: its socket is left as it was.
        assert!(path.exists());
    }

    #[test]
    fn a_launch_does_not_hand_over_to_another_users_socket() {
        let folder = folder("foreign-server");
        std::fs::create_dir(&folder).unwrap();
        std::fs::set_permissions(&folder, PermissionsExt::from_mode(0o700)).unwrap();
        let path = folder.join(SOCKET);
        let squatter = UnixListener::bind(&path).unwrap();
        // The socket is another user's: nothing is sent to it, and this launch takes the path.
        let ids = real(&folder, [Some(real_uid(&folder) + 7)]);
        let (_lock, rx) = first(&folder, ids);
        let (mut theirs, _) = squatter.accept().unwrap();
        let mut got = Vec::new();
        theirs.read_to_end(&mut got).unwrap();
        assert!(got.is_empty(), "{got:?}");
        send_raw(&path, &message("/new", &[]));
        assert_eq!(rx.recv_timeout(PATIENCE).unwrap().cwd, "/new");
        // Nor when it cannot tell whose it is.
        let folder = self::folder("unknown-server");
        std::fs::create_dir(&folder).unwrap();
        std::fs::set_permissions(&folder, PermissionsExt::from_mode(0o700)).unwrap();
        let squatter = UnixListener::bind(folder.join(SOCKET)).unwrap();
        let (_lock, _rx) = first(&folder, real(&folder, [None]));
        let (mut theirs, _) = squatter.accept().unwrap();
        let mut got = Vec::new();
        theirs.read_to_end(&mut got).unwrap();
        assert!(got.is_empty(), "{got:?}");
    }

    #[test]
    fn a_stale_socket_is_replaced() {
        let folder = folder("stale");
        std::fs::create_dir(&folder).unwrap();
        std::fs::set_permissions(&folder, PermissionsExt::from_mode(0o700)).unwrap();
        let path = folder.join(SOCKET);
        drop(UnixListener::bind(&path).unwrap());
        assert!(path.exists());
        let (_lock, rx) = first(&folder, real(&folder, []));
        assert_eq!(mode(&path), 0o600);
        send_raw(&path, &message("/fresh", &[]));
        assert_eq!(rx.recv_timeout(PATIENCE).unwrap().cwd, "/fresh");
        // Any other file there too (macOS refuses to connect to one as no socket, Linux as
        // nobody listening).
        let folder = self::folder("stale-file");
        std::fs::create_dir(&folder).unwrap();
        std::fs::set_permissions(&folder, PermissionsExt::from_mode(0o700)).unwrap();
        let path = folder.join(SOCKET);
        std::fs::write(&path, "junk").unwrap();
        let (_lock, rx) = first(&folder, real(&folder, []));
        send_raw(&path, &message("/over-a-file", &[]));
        assert_eq!(rx.recv_timeout(PATIENCE).unwrap().cwd, "/over-a-file");
    }

    #[test]
    fn the_lock_removes_its_own_socket_only() {
        let folder = folder("drop");
        let path = folder.join(SOCKET);
        let (lock, _rx) = first(&folder, real(&folder, []));
        drop(lock);
        assert!(!path.exists());
        // Another file at the path by then is left.
        let (lock, _rx) = first(&folder, real(&folder, []));
        std::fs::remove_file(&path).unwrap();
        std::fs::write(&path, "other").unwrap();
        drop(lock);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "other");
    }

    #[test]
    fn a_folder_that_is_not_private_and_ours_is_refused() {
        let refused = |folder: &Path, me: u32| {
            let err = claim(folder, Ids::with(me, []), b"x", launches().0)
                .err()
                .unwrap();
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied, "{err}");
            assert!(!folder.join(SOCKET).exists());
        };
        // Others may open it.
        let open = folder("open");
        std::fs::create_dir(&open).unwrap();
        std::fs::set_permissions(&open, PermissionsExt::from_mode(0o750)).unwrap();
        let me = real_uid(&open);
        refused(&open, me);
        // Another user's.
        let theirs = folder("theirs");
        std::fs::create_dir(&theirs).unwrap();
        std::fs::set_permissions(&theirs, PermissionsExt::from_mode(0o700)).unwrap();
        refused(&theirs, me + 1);
        // A file, private as it is.
        let file = folder("file");
        std::fs::write(&file, "").unwrap();
        std::fs::set_permissions(&file, PermissionsExt::from_mode(0o600)).unwrap();
        refused(&file, me);
        // A link to a private folder of ours.
        let target = folder("target");
        std::fs::create_dir(&target).unwrap();
        std::fs::set_permissions(&target, PermissionsExt::from_mode(0o700)).unwrap();
        let link = folder("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        refused(&link, me);
    }

    #[test]
    fn a_socket_that_cannot_be_reached_or_bound_is_an_error() {
        // No parent folder.
        let missing = folder("missing").join("no").join("app");
        let err = claim(&missing, Ids::ours(), b"x", launches().0)
            .err()
            .unwrap();
        assert_eq!(err.kind(), io::ErrorKind::NotFound, "{err}");
        // A path longer than a socket's address holds.
        let long = folder("long").parent().unwrap().join("l".repeat(120));
        let me = real_uid(long.parent().unwrap());
        assert!(claim(&long, Ids::with(me, []), b"x", launches().0).is_err());
        // A folder at the socket's path.
        let folder = folder("taken");
        std::fs::create_dir(&folder).unwrap();
        std::fs::set_permissions(&folder, PermissionsExt::from_mode(0o700)).unwrap();
        std::fs::create_dir(folder.join(SOCKET)).unwrap();
        assert!(claim(&folder, Ids::with(me, []), b"x", launches().0).is_err());
        assert!(folder.join(SOCKET).is_dir());
    }

    /// An app with the plugin over `temp`; `exited` tells whether it handed over.
    fn app(
        temp: Option<PathBuf>,
        ids: Ids,
        launches: std::sync::mpsc::Sender<(Vec<String>, String)>,
    ) -> (tauri::App<tauri::test::MockRuntime>, Arc<AtomicBool>) {
        let exited = Arc::new(AtomicBool::new(false));
        let flag = exited.clone();
        let plugin = init(
            temp,
            ids,
            move || flag.store(true, SeqCst),
            move |_: &AppHandle<tauri::test::MockRuntime>, args: Vec<String>, cwd: String| {
                let _ = launches.send((args, cwd));
            },
        );
        // The mock context has no identifier; the app's always has one.
        let mut context = mock_context(noop_assets());
        context.config_mut().identifier = "com.example.hive.dev".to_owned();
        let app = mock_builder().plugin(plugin).build(context).unwrap();
        (app, exited)
    }

    #[test]
    fn as_a_plugin_a_second_app_hands_over_and_ends() {
        let temp = crate::tests::scratch("si-plugin");
        let me = real_uid(&temp);
        let (tx, rx) = channel();
        let (first, first_exited) = app(Some(temp.clone()), Ids::with(me, []), tx.clone());
        assert!(!first_exited.load(SeqCst));
        let identifier = first.config().identifier.clone();
        let socket = temp.join(&identifier).join(SOCKET);
        assert_eq!(mode(&socket), 0o600);
        let (_second, second_exited) = app(Some(temp.clone()), Ids::with(me, []), tx);
        assert!(second_exited.load(SeqCst));
        // This test process's own arguments and folder.
        let (args, cwd) = rx.recv_timeout(PATIENCE).unwrap();
        let this: Vec<String> = std::env::args().collect();
        assert_eq!(args, this);
        assert_eq!(cwd, std::env::current_dir().unwrap().to_string_lossy());
        // Exiting (and restarting) releases the socket.
        first.cleanup_before_exit();
        assert!(!socket.exists());
    }

    #[test]
    fn as_a_plugin_without_a_folder_or_a_claim_the_app_runs_alone() {
        let (tx, _rx) = channel();
        let (_app, exited) = app(None, Ids::ours(), tx.clone());
        assert!(!exited.load(SeqCst));
        // A folder of another user's: no socket, the app runs on.
        let temp = crate::tests::scratch("si-plugin-refused");
        let (app, exited) = app(Some(temp.clone()), Ids::with(real_uid(&temp) + 1, []), tx);
        assert!(!exited.load(SeqCst));
        let socket = temp.join(&app.config().identifier).join(SOCKET);
        assert!(!socket.exists());
    }
}
