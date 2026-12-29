use super::*;
use crate::code::tests::{fake_server, real_dir};
use crate::program::write_program;

/// A worktree `w`, a server's folder `srv` with the program `ls`, and a sandbox of the program
/// `exec` whose files go to `hive/cache`; the user's home is `home`.
struct Setup {
    dir: tempfile::TempDir,
    sandbox: Sandbox,
}

impl Setup {
    fn new(exec: &str) -> Self {
        let dir = real_dir();
        for folder in ["w", "srv", "home"] {
            std::fs::create_dir(dir.path().join(folder)).unwrap();
        }
        write_program(
            &dir.path().join("srv/ls"),
            std::fs::read(fake_server()).unwrap(),
        );
        let sandbox = Sandbox::new(
            exec.into(),
            dir.path().join("hive/cache"),
            Some(dir.path().join("home")),
        );
        Self { dir, sandbox }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }

    fn stored(&self, program: &str) -> Arc<Stored> {
        Arc::new(Stored {
            name: "fake-ls".into(),
            program: self.at(program),
            folder: self.at("srv"),
            held: Box::new(()),
        })
    }

    fn confine(&self, root: &Path, program: &str) -> io::Result<Confined> {
        let place = ("/dev/shop", "python", "python");
        self.sandbox.confine(self.stored(program), root, place)
    }

    fn refused(&self, root: &Path, program: &str) -> String {
        self.confine(root, program).unwrap_err().to_string()
    }
}

#[test]
fn a_server_is_limited_only_on_a_mac_and_never_on_a_remote_host() {
    let dir = || PathBuf::from("/h/.hive/cache");
    assert!(Sandbox::on("macos", dir(), false).is_some());
    assert!(Sandbox::on("macos", dir(), true).is_none());
    assert!(Sandbox::on("linux", dir(), false).is_none());
    let here = Sandbox::here(dir(), false);
    assert_eq!(here.is_some(), cfg!(target_os = "macos"));
    assert!(Sandbox::here(dir(), true).is_none());
    let mac = Sandbox::on("macos", dir(), false).unwrap();
    assert_eq!(mac.exec, Path::new("/usr/bin/sandbox-exec"));
    // Whose folders a project never holds: Hive's, and the user's home.
    let home = std::env::var_os("HOME").map(PathBuf::from);
    assert_eq!((mac.dir, mac.home), (dir(), home));
}

/// The profile is the one the human approved with the spike (§6.4), kept whole in `approved.sb`: a
/// change is a change of that decision, and is made in both files.
#[test]
fn the_profile_is_the_approved_one() {
    assert_eq!(PROFILE, include_str!("approved.sb"));
}

#[test]
fn a_limited_server_is_started_with_its_real_paths_as_parameters_and_an_environment_of_its_own() {
    let setup = Setup::new("/bin/sh");
    // Behind a link, as a folder in macOS's `/tmp` is.
    std::os::unix::fs::symlink(setup.at("srv"), setup.at("link")).unwrap();
    let stored = Arc::new(Stored {
        name: "fake-ls".into(),
        program: setup.at("link/ls"),
        folder: setup.at("link"),
        held: Box::new(()),
    });
    let place = ("/dev/shop", "python", "python");
    let confined = (setup.sandbox)
        .confine(stored, &setup.at("w"), place)
        .unwrap();
    assert_eq!(confined.exec(), Path::new("/bin/sh"));
    let files = setup.at("hive/cache/sandbox");
    let cache = setup.sandbox.caches().open("/dev/shop", "python", "python");
    let cache = cache.unwrap();
    assert!(cache.starts_with(setup.at("hive/cache/servers")));
    let args: Vec<String> = (confined.args().iter())
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let of = |name: &str, path: &Path| format!("{name}={}", path.display());
    let wanted = [
        "-f".to_owned(),
        files.join("server.sb").display().to_string(),
        "-D".to_owned(),
        of("PROGRAM", &setup.at("srv/ls")),
        "-D".to_owned(),
        of("WORKTREE", &setup.at("w")),
        "-D".to_owned(),
        of("SERVER", &setup.at("srv")),
        "-D".to_owned(),
        of("CACHE", &cache),
        setup.at("srv/ls").display().to_string(),
    ];
    assert_eq!(args, wanted);
    let empty = files.join("path");
    let (empty, own) = (empty.as_os_str(), cache.as_os_str());
    assert_eq!(
        confined.env(),
        [("PATH", empty), ("HOME", own), ("TMPDIR", own)]
    );
    assert_eq!(std::fs::read_dir(empty).unwrap().count(), 0);
    let profile = files.join("server.sb");
    assert_eq!(std::fs::read_to_string(&profile).unwrap(), PROFILE);
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&profile), mode(&files)), (0o600, 0o700));
    // An older Hive's, or one changed: made again.
    std::fs::write(&profile, "(version 1)(allow default)").unwrap();
    setup.confine(&setup.at("w"), "srv/ls").unwrap();
    assert_eq!(std::fs::read_to_string(&profile).unwrap(), PROFILE);
}

#[test]
fn what_the_limits_stand_on_is_checked_before_anything_starts() {
    let setup = Setup::new("/bin/sh");
    let w = setup.at("w");
    // `sandbox-exec` missing.
    let none = Setup::new("/no/sandbox-exec");
    assert_eq!(
        none.refused(&none.at("w"), "srv/ls"),
        "/no/sandbox-exec is not there"
    );
    assert!(!none.at("hive").exists());
    // The worktree behind a link, or gone.
    let link = setup.at("link");
    std::os::unix::fs::symlink(&w, &link).unwrap();
    let behind = format!("{} is behind a link", link.display());
    assert_eq!(setup.refused(&link, "srv/ls"), behind);
    assert!(setup.confine(&setup.at("gone"), "srv/ls").is_err());
    // A project that holds the user's home, or Hive's folder, or is one.
    let all = setup.dir.path();
    let holds = |root: &Path| format!("{} holds your home or Hive's", root.display());
    assert_eq!(setup.refused(all, "srv/ls"), holds(all));
    let home = setup.at("home");
    assert_eq!(setup.refused(&home, "srv/ls"), holds(&home));
    let hive = setup.at("hive");
    assert_eq!(setup.refused(&hive, "srv/ls"), holds(&hive));
    // The home folder not known, or not there to tell what holds it.
    for (home, why) in [
        (None, "your home folder is not known"),
        (Some(setup.at("no-home")), "No such file or directory"),
    ] {
        let sandbox = Sandbox::new("/bin/sh".into(), setup.at("hive/cache"), home);
        let place = ("/dev/shop", "python", "python");
        let refused = sandbox.confine(setup.stored("srv/ls"), &w, place);
        let refused = refused.unwrap_err().to_string();
        assert!(refused.starts_with(why), "{refused}");
    }
    // A program that is not among the server's files, or is a link out of them, or gone.
    std::fs::write(setup.at("other"), "").unwrap();
    std::os::unix::fs::symlink(setup.at("other"), setup.at("srv/out")).unwrap();
    let not_in = format!("{} is not in its folder", setup.at("other").display());
    assert_eq!(setup.refused(&w, "other"), not_in);
    assert_eq!(setup.refused(&w, "srv/out"), not_in);
    assert!(setup.confine(&w, "srv/gone").is_err());
    // The folder that is its `PATH` holds a program.
    setup.confine(&w, "srv/ls").unwrap();
    let path = setup.at("hive/cache/sandbox/path");
    std::fs::write(path.join("node"), "").unwrap();
    let full = format!("{} is not empty", path.display());
    assert_eq!(setup.refused(&w, "srv/ls"), full);
    // Nothing can be written there.
    let shut = Setup::new("/bin/sh");
    std::fs::write(shut.at("hive"), "").unwrap();
    assert!(shut.confine(&shut.at("w"), "srv/ls").is_err());
}

/// A stand-in for `sandbox-exec` that limits nothing: it writes the arguments it got to
/// `<its path>.log`, and starts the program after them.
pub(crate) fn fake_exec(path: &Path) {
    write_program(
        path,
        "#!/bin/sh\necho \"$@\" >> \"$0.log\"\n\
         while [ \"$1\" = -f ] || [ \"$1\" = -D ]; do shift 2; done\nexec \"$@\"\n",
    );
}

/// §6.4's table of what was tried, from Hive's own command, each line with the same attempt made
/// outside the sandbox. macOS only: there is no other sandbox.
#[cfg(target_os = "macos")]
mod tried {
    use super::*;
    use crate::code::server::{Spec, command};

    /// The program that tries each thing itself (`tests/fixtures/sandbox_probe.c`), at `path`.
    fn probe(path: &Path) {
        built(path, &[]);
    }

    /// The probe, built by the C compiler with `args`.
    fn built(path: &Path, args: &[&str]) {
        let source = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/sandbox_probe.c"
        );
        let cc = std::process::Command::new("cc")
            .args(args)
            .arg("-o")
            .arg(path)
            .arg(source)
            .status();
        assert!(cc.unwrap().success());
    }

    struct Tried {
        setup: Setup,
        root: PathBuf,
        confined: Arc<Confined>,
    }

    impl Tried {
        /// The probe as a server of the worktree `root`.
        fn new(root: &str) -> Self {
            let setup = Setup::new(EXEC);
            probe(&setup.at("srv/probe"));
            let root = setup.at(root);
            std::fs::create_dir_all(&root).unwrap();
            let confined = Arc::new(setup.confine(&root, "srv/probe").unwrap());
            Self {
                setup,
                root,
                confined,
            }
        }

        fn run(&self, confined: Option<&Arc<Confined>>, args: &[&str]) -> String {
            let spec = Spec {
                program: self.setup.at("srv/probe"),
                args: args.iter().map(|&arg| arg.to_owned()).collect(),
                root: self.root.clone(),
                path: "/usr/bin:/bin".into(),
                confined: confined.cloned(),
                told: false,
                stored: None,
            };
            let mut command = command(&spec, Some(Path::new("/usr/bin/nice")));
            let out = command.as_std_mut().stdin(std::process::Stdio::null());
            let out = out.output().unwrap();
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{args:?}: {err}");
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.trim_end().to_owned()
        }

        fn inside(&self, args: &[&str]) -> String {
            self.run(Some(&self.confined), args)
        }

        fn outside(&self, args: &[&str]) -> String {
            self.run(None, args)
        }

        /// Refused in the sandbox, and possible outside it.
        fn refused(&self, args: &[&str]) {
            assert_eq!(self.inside(args), "refused", "{args:?}");
            assert_eq!(self.outside(args), "ok", "{args:?} outside");
        }

        fn allowed(&self, args: &[&str]) {
            assert_eq!(self.inside(args), "ok", "{args:?}");
        }
    }

    fn text(path: &Path) -> &str {
        path.to_str().unwrap()
    }

    #[test]
    fn files_outside_are_refused_and_the_projects_are_read() {
        let tried = Tried::new("w");
        let at = |path: &str| tried.setup.at(path);
        for (path, folder) in [("w/sub", true), ("home/.ssh", true), ("home/key", false)] {
            match folder {
                true => std::fs::create_dir(at(path)).unwrap(),
                false => std::fs::write(at(path), "secret").unwrap(),
            }
        }
        std::fs::write(at("w/sub/a.ts"), "x").unwrap();
        std::fs::write(at("w/.env"), "x").unwrap();
        for path in ["w/sub/a.ts", "w/.env", "srv/ls"] {
            tried.allowed(&["read", text(&at(path))]);
        }
        tried.allowed(&["list", text(&at("w"))]);
        // Read, or ask about, a file outside.
        tried.refused(&["read", text(&at("home/key"))]);
        tried.refused(&["stat", text(&at("home/key"))]);
        tried.refused(&["list", text(&at("home/.ssh"))]);
        tried.refused(&["read", "/etc/hosts"]);
        // List the folder above, or `/Users`; the names in `/` are left open.
        tried.refused(&["list", text(tried.setup.dir.path())]);
        tried.refused(&["list", "/Users"]);
        tried.allowed(&["list", "/"]);
        // Read through a link inside the project, of a file and of a folder.
        std::os::unix::fs::symlink(at("home/key"), at("w/key")).unwrap();
        std::os::unix::fs::symlink(at("home"), at("w/home")).unwrap();
        tried.refused(&["read", text(&at("w/key"))]);
        tried.refused(&["read", text(&at("w/home/key"))]);
        tried.refused(&["list", text(&at("w/home"))]);
    }

    #[test]
    fn only_the_cache_is_written() {
        let tried = Tried::new("w");
        let at = |path: &str| tried.setup.at(path);
        std::fs::write(at("w/a.ts"), "x").unwrap();
        tried.refused(&["write", text(&at("w/a.ts"))]);
        tried.refused(&["write", text(&at("w/new.ts"))]);
        tried.refused(&["write", text(&at("home/new"))]);
        tried.refused(&["write", text(&at("srv/new"))]);
        let cache = tried.confined.cache.clone();
        tried.allowed(&["write", text(&cache.join("kept"))]);
        tried.allowed(&["read", text(&cache.join("kept"))]);
        assert!(cache.join("kept").is_file());
        // Another project's cache, and the profile, are not its own.
        let place = ("/dev/other", "python", "python");
        let other =
            tried
                .setup
                .sandbox
                .confine(tried.setup.stored("srv/probe"), &tried.root, place);
        let other = other.unwrap().cache;
        std::fs::write(other.join("kept"), "x").unwrap();
        tried.refused(&["read", text(&other.join("kept"))]);
        tried.refused(&["write", text(&other.join("new"))]);
        tried.refused(&["write", text(&at("hive/cache/sandbox/server.sb"))]);
        // A link in its cache gives it nothing, nor one in the cache's place.
        std::os::unix::fs::symlink(at("home"), cache.join("home")).unwrap();
        tried.refused(&["write", text(&cache.join("home/other"))]);
        std::fs::remove_dir_all(&cache).unwrap();
        std::fs::create_dir(&cache).unwrap();
        tried.allowed(&["swap", text(&cache), text(&at("home"))]);
        tried.refused(&["write", text(&cache.join("third"))]);
        // The next server has a cache of its own again.
        let next = Arc::new(tried.setup.confine(&tried.root, "srv/probe").unwrap());
        assert_eq!(next.cache, cache);
        assert!(cache.symlink_metadata().unwrap().is_dir());
        let home = at("home/new");
        assert_eq!(tried.run(Some(&next), &["read", text(&home)]), "refused");
    }

    #[test]
    fn no_other_program_is_started_or_signalled() {
        let tried = Tried::new("w");
        tried.refused(&["exec", "/bin/sh"]);
        tried.refused(&["spawn", "/bin/sh"]);
        tried.refused(&["fork"]);
        // One in the project, or that it wrote to its cache.
        for folder in [tried.root.clone(), tried.confined.cache.clone()] {
            let program = folder.join("tool");
            write_program(
                &program,
                std::fs::read(tried.setup.at("srv/probe")).unwrap(),
            );
            tried.refused(&["spawn", text(&program)]);
            // Nor becomes it: that makes no process, so it is another line that refuses it.
            tried.refused(&["exec", text(&program)]);
        }
        let mut other = std::process::Command::new(fake_server())
            .arg("noread")
            .spawn()
            .unwrap();
        let pid = other.id().to_string();
        let got = [
            tried.inside(&["kill", &pid]),
            tried.outside(&["kill", &pid]),
        ];
        other.kill().unwrap();
        other.wait().unwrap();
        assert_eq!(got, ["refused", "ok"]);
    }

    /// What macOS and a server need to run at all, and nothing beside it.
    #[test]
    fn what_a_program_needs_to_run_is_left_open() {
        let tried = Tried::new("w");
        let at = |path: &str| tried.setup.at(path);
        tried.allowed(&["self"]);
        for name in ["hw.ncpu", "kern.osversion", "kern.hostname", "kern.version"] {
            tried.allowed(&["sysctl", name]);
        }
        tried.refused(&["sysctl", "kern.boottime"]);
        // The folders above its own are there, but not listed.
        for folder in [
            tried.setup.dir.path(),
            &at("hive/cache"),
            Path::new("/Users"),
        ] {
            let known = match folder {
                folder if at("w").starts_with(folder) || folder == at("hive/cache") => "ok",
                _ => "refused",
            };
            assert_eq!(tried.inside(&["stat", text(folder)]), known, "{folder:?}");
            tried.refused(&["list", text(folder)]);
        }
        tried.allowed(&["read", "/dev/urandom"]);
        tried.allowed(&["write", "/dev/null"]);
        tried.refused(&["read", "/dev/zero"]);
        tried.refused(&["write", "/dev/zero"]);
    }

    #[test]
    fn nothing_is_connected_to() {
        let tried = Tried::new("w");
        let tcp = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = tcp.local_addr().unwrap().port().to_string();
        tried.refused(&["tcp", &port]);
        // Where it may read files, too.
        let socket = tried.root.join("s");
        let _unix = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        tried.refused(&["unix", text(&socket)]);
    }

    #[test]
    fn no_system_service_is_reached() {
        let tried = Tried::new("w");
        for service in [
            // Launch Services, which starts programs from outside.
            "com.apple.coreservices.launchservicesd",
            // The keychain's.
            "com.apple.SecurityServer",
            // File events.
            "com.apple.FSEvents",
        ] {
            tried.refused(&["mach", service]);
        }
        // The pasteboard is there only where someone is logged in.
        let pasteboard = ["mach", "com.apple.pasteboard.1"];
        assert_eq!(tried.inside(&pasteboard), "refused");
        assert_ne!(tried.outside(&pasteboard), "refused");
    }

    /// A project's folder named to break out of the profile is a folder's name.
    #[test]
    fn a_folders_name_says_nothing_to_the_profile() {
        for name in [
            "x\") (allow default) (subpath \"y",
            "x\")) (allow default) ; ",
            "-D PROGRAM=x $(touch y) \\\" 'z'",
        ] {
            let tried = Tried::new(name);
            std::fs::write(tried.setup.at("home/key"), "secret").unwrap();
            std::fs::write(tried.root.join("a.ts"), "x").unwrap();
            tried.allowed(&["read", text(&tried.root.join("a.ts"))]);
            tried.refused(&["read", text(&tried.setup.at("home/key"))]);
            tried.refused(&["spawn", "/bin/sh"]);
            tried.refused(&["write", text(&tried.root.join("new"))]);
        }
    }

    /// The one thing §6.4 leaves open. When macOS closes it, this says so, and the text shown to
    /// the user can lose its warning.
    #[test]
    fn another_programs_environment_is_not_hidden() {
        let tried = Tried::new("w");
        let mut other = std::process::Command::new(fake_server())
            .arg("noread")
            .env("HIVE_TEST_MARK", "seen-from-outside")
            .spawn()
            .unwrap();
        let args = ["args", &other.id().to_string()];
        let got = [tried.inside(&args), tried.outside(&args)];
        other.kill().unwrap();
        other.wait().unwrap();
        for got in got {
            assert!(got.contains("HIVE_TEST_MARK=seen-from-outside"), "{got}");
        }
    }

    /// Nor does the profile keep a server from loading code from the project or its cache, whose
    /// files it may read: its line on `file-map-executable` lists where code is loaded from, but
    /// macOS refuses the rest only when a profile denies it by name, which `(deny default)` is not.
    /// What is loaded runs inside the same limits. When macOS refuses it, this says so.
    #[test]
    fn code_is_loaded_from_wherever_it_is_read() {
        let tried = Tried::new("w");
        let cache = tried.confined.cache.clone();
        for folder in [tried.setup.at("srv"), tried.root.clone(), cache] {
            let library = folder.join("library");
            built(&library, &["-dynamiclib"]);
            tried.allowed(&["load", text(&library)]);
        }
    }

    #[test]
    fn its_environment_is_the_three_variables_alone() {
        let tried = Tried::new("w");
        let mut env: Vec<String> = tried.inside(&["env"]).lines().map(str::to_owned).collect();
        env.sort();
        let cache = text(&tried.confined.cache);
        let path = tried.setup.at("hive/cache/sandbox/path");
        let wanted = [
            format!("HOME={cache}"),
            format!("PATH={}", path.display()),
            format!("TMPDIR={cache}"),
        ];
        assert_eq!(env, wanted);
        assert!(tried.outside(&["env"]).contains("PATH=/usr/bin:/bin"));
    }
}
