//! Every Claude account reads the user's `~/.claude/CLAUDE.md` (33.22). With
//! `CLAUDE_CONFIG_DIR` set to an account's folder (D22.15, #48), Claude Code reads that
//! folder's `CLAUDE.md` instead of `~/.claude/CLAUDE.md`; the shared plugin (21.9) cannot carry
//! instructions. So each account's `CLAUDE.md` imports the user's one: Hive makes it, holding
//! only the import, where there is none, and never edits one there already but on the user's
//! click ([`add`]). `~/.claude/rules` cannot be imported (a folder).

use std::fs::{File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use hive_protocol::{AccountInstructions, InstructionsState};

/// The file Claude Code reads an account's instructions from, in its folder.
pub const FILE: &str = "CLAUDE.md";
/// The line that imports the user's own instructions.
pub const LINE: &str = "@~/.claude/CLAUDE.md";
/// What Hive puts in a `CLAUDE.md` it makes: the import alone.
const CONTENT: &[u8] = b"@~/.claude/CLAUDE.md\n";
/// The largest `CLAUDE.md` read: a larger one is [`InstructionsState::Unreadable`].
pub const READ_LIMIT: u64 = 1024 * 1024;

/// The temporary files made so far, so each has a name of its own.
static TEMP: AtomicU64 = AtomicU64::new(0);

/// Whether `dir` is the user's own `~/.claude` (`home`'s), whose `CLAUDE.md` is the one
/// imported: spelled so, or the same folder by another path.
pub fn is_global(dir: &Path, home: Option<&Path>) -> bool {
    let Some(global) = home.map(|home| home.join(".claude")) else {
        return false;
    };
    dir == global
        || std::fs::canonicalize(dir)
            .is_ok_and(|dir| std::fs::canonicalize(&global).is_ok_and(|global| dir == global))
}

/// Makes `<dir>/CLAUDE.md` holding the import when there is none: made new, `0600`, never
/// through a link nor over anything there (a file, a link, a FIFO), the folder as it is.
/// Nothing for the user's own `~/.claude`. Whether it was made.
pub fn ensure(dir: &Path, home: Option<&Path>) -> io::Result<bool> {
    if is_global(dir, home) {
        return Ok(false);
    }
    match create(&dir.join(FILE), CONTENT, 0o600) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(err) => Err(err),
    }
}

/// What the `CLAUDE.md` of the account whose folder is `dir` is; `None` for the user's own
/// `~/.claude`. A link is followed to read it only (as Claude Code reads it). One that is the
/// user's own `CLAUDE.md` (a link to it, or a hard link) is read by that account already; a
/// folder gone is unreadable (no file can be made in it).
pub fn state(dir: &str, home: Option<&Path>) -> Option<AccountInstructions> {
    let folder = Path::new(dir);
    if is_global(folder, home) {
        return None;
    }
    let file = folder.join(FILE);
    let imports = |text: &[u8]| imports(text, folder, home);
    let (state, error) = match file.symlink_metadata() {
        _ if is_global_file(&file, home) => (InstructionsState::Imported, None),
        Err(err) if err.kind() == io::ErrorKind::NotFound && !folder.exists() => {
            let gone = "the folder is gone".to_owned();
            (InstructionsState::Unreadable, Some(gone))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => (InstructionsState::Missing, None),
        Ok(meta) if meta.file_type().is_symlink() => match read(&file, true) {
            Ok((_, text)) if imports(&text) => (InstructionsState::Imported, None),
            _ => (InstructionsState::Link, None),
        },
        Ok(_) => match read(&file, false) {
            Ok((_, text)) if imports(&text) => (InstructionsState::Imported, None),
            Ok(_) => (InstructionsState::Without, None),
            Err(err) => (InstructionsState::Unreadable, Some(err.to_string())),
        },
        Err(err) => (InstructionsState::Unreadable, Some(err.to_string())),
    };
    let config_dir = dir.to_owned();
    Some(AccountInstructions {
        config_dir,
        state,
        error,
    })
}

/// Adds the import at the top of `<dir>/CLAUDE.md`, or makes that file with it when there is
/// none (33.22's button, the user's click): the only write Hive makes to an existing one.
/// Never through a link; the file replaced in one step, keeping its mode. Nothing when it
/// imports already, or is the user's own `CLAUDE.md` (a link or a hard link to it). Refused for
/// the user's own `~/.claude`.
///
/// The file is read, then the new one renamed over it: an edit saved in between (by an editor,
/// in that instant after the click) is lost. Only the click opens that window, so nothing
/// locks the file.
pub fn add(dir: &Path, home: Option<&Path>) -> Result<(), String> {
    let file = dir.join(FILE);
    let shown = file.display();
    if is_global(dir, home) {
        return Err(format!("{} is ~/.claude itself", dir.display()));
    }
    if is_global_file(&file, home) {
        return Ok(());
    }
    let (mode, text) = match file.symlink_metadata() {
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            let made = create(&file, CONTENT, 0o600);
            return made
                .map(drop)
                .map_err(|err| format!("Cannot make {shown}: {err}"));
        }
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(format!(
                "{shown} is a link: add {LINE} to the file it leads to"
            ));
        }
        _ => read(&file, false).map_err(|err| format!("Cannot read {shown}: {err}"))?,
    };
    if imports(&text, dir, home) {
        return Ok(());
    }
    let bytes = [CONTENT, &text].concat();
    replace(&file, &bytes, mode).map_err(|err| format!("Cannot write {shown}: {err}"))
}

/// Whether `text`, the `CLAUDE.md` of the account folder `dir`, has a line that imports the
/// user's own `CLAUDE.md` (`home`'s), blanks around it aside: [`LINE`], or `@` and another path
/// naming that file, as Claude Code reads one: from the home folder (`~/`), absolute, or from
/// `dir`, a space written `\ `. An import inside a longer line, or inside a fenced code block
/// (` ``` ` or `~~~`, which Claude Code skips), does not count.
pub fn imports(text: &[u8], dir: &Path, home: Option<&Path>) -> bool {
    // The file's identity, read once, for a line naming it by another path.
    let global = home.and_then(|home| file_id(&home.join(".claude").join(FILE)));
    let same = |named: &Path| {
        global
            .as_ref()
            .is_some_and(|id| file_id(named).as_ref() == Some(id))
    };
    let mut fence = None;
    text.split(|&b| b == b'\n').any(|line| {
        let line = line.trim_ascii();
        match (fence, fence_of(line)) {
            (None, Some(opened)) => fence = Some(opened),
            (Some(opened), Some(closed)) if opened == closed => fence = None,
            (None, None) => return names_global(line, dir, home, &same),
            (Some(_), _) => {}
        }
        false
    })
}

/// The fence `line` opens or closes a code block with: its character (`` ` `` or `~`).
fn fence_of(line: &[u8]) -> Option<u8> {
    b"`~".iter().copied().find(|&c| line.starts_with(&[c; 3]))
}

/// Whether the import `line` names `home`'s `.claude/CLAUDE.md`: by its path, or by another
/// path to a file named `CLAUDE.md` (any case) that is that file (`same`); a file of `@`
/// lines costs no lookup each.
fn names_global(
    line: &[u8],
    dir: &Path,
    home: Option<&Path>,
    same: &dyn Fn(&Path) -> bool,
) -> bool {
    if line == LINE.as_bytes() {
        return true;
    }
    let (Some(home), Some(Ok(path))) = (home, line.strip_prefix(b"@").map(std::str::from_utf8))
    else {
        return false;
    };
    if path.replace("\\ ", "").contains(char::is_whitespace) {
        return false;
    }
    let path = path.replace("\\ ", " ");
    let named = lexical(&match path.strip_prefix("~/") {
        Some(inside) => home.join(inside),
        // An absolute path replaces `dir`.
        None => dir.join(path),
    });
    let named_so = |name: &std::ffi::OsStr| name.eq_ignore_ascii_case(FILE);
    named == lexical(&home.join(".claude").join(FILE))
        || named.file_name().is_some_and(named_so) && same(&named)
}

/// `path` with its `..` resolved by name alone (`components` drops a `.` inside it).
pub(crate) fn lexical(path: &Path) -> PathBuf {
    let mut resolved = PathBuf::new();
    for part in path.components() {
        if part == std::path::Component::ParentDir {
            resolved.pop();
        } else {
            resolved.push(part);
        }
    }
    resolved
}

/// Whether `file` is the user's own `CLAUDE.md` (`home`'s), by any path or link to it, or a
/// hard link.
fn is_global_file(file: &Path, home: Option<&Path>) -> bool {
    let global = |home: &Path| file_id(&home.join(".claude").join(FILE));
    file_id(file).is_some_and(|id| home.and_then(global) == Some(id))
}

/// A file's identity, links followed: its (device, inode); Windows has its own
/// ([`crate::windows::file_id`]).
#[cfg(unix)]
fn file_id(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).map(|m| (m.dev(), m.ino())).ok()
}

#[cfg(windows)]
use crate::windows::file_id;

/// The permission bits and bytes of the regular file `file`, at most [`READ_LIMIT`]: never
/// waiting on a FIFO, nor through a link unless `follow`.
fn read(file: &Path, follow: bool) -> io::Result<(u32, Vec<u8>)> {
    let mut opened = open(file, follow)?;
    let regular = opened.metadata().ok().filter(std::fs::Metadata::is_file);
    let meta = regular.ok_or_else(|| io::Error::other("not a regular file"))?;
    let bytes = crate::git::read_limited(&mut opened, READ_LIMIT)?;
    Ok((crate::mode::of(&meta) & 0o7777, bytes))
}

/// `file` opened to read without waiting (a FIFO opens at once), and through a link only when
/// `follow` ([`crate::changes::open_nonblocking`] otherwise).
fn open(file: &Path, follow: bool) -> io::Result<File> {
    #[cfg(unix)]
    if follow {
        use std::os::unix::fs::OpenOptionsExt;
        let mut options = OpenOptions::new();
        return options
            .read(true)
            .custom_flags(nix::libc::O_NONBLOCK)
            .open(file);
    }
    // Windows has no FIFO to wait on; a link is followed there.
    #[cfg(windows)]
    let _ = follow;
    crate::changes::open_nonblocking(file)
}

/// Makes `file` with `bytes` and `mode` (less the umask), never over anything there nor
/// through a link (a new file only); none is left when the write fails.
fn create(file: &Path, bytes: &[u8], mode: u32) -> io::Result<File> {
    create_with(file, mode, &|made| made.write_all(bytes))
}

/// [`create`], `write` writing it.
fn create_with(
    file: &Path,
    mode: u32,
    write: &dyn Fn(&mut File) -> io::Result<()>,
) -> io::Result<File> {
    let mut options = OpenOptions::new();
    let options = crate::mode::create(options.write(true).create_new(true), mode);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(options, nix::libc::O_NOFOLLOW);
    let mut made = options.open(file)?;
    match write(&mut made).and_then(|()| made.sync_all()) {
        Ok(()) => Ok(made),
        Err(err) => {
            let _ = std::fs::remove_file(file);
            Err(err)
        }
    }
}

/// Replaces `file` with `bytes` in one step, with exactly `mode`: written to a new hidden file
/// beside it, then renamed over it (a link swapped in meanwhile is replaced, never written
/// through). None is left when it fails.
fn replace(file: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    let temp = temp_beside(file);
    let made = create(&temp, bytes, mode)?;
    let renamed = crate::mode::set(&made, mode).and_then(|()| std::fs::rename(&temp, file));
    if renamed.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    renamed
}

/// A hidden name beside `file` no other write of Hive's uses.
fn temp_beside(file: &Path) -> PathBuf {
    let n = TEMP.fetch_add(1, Ordering::Relaxed);
    let name = format!(".{FILE}.hive-{}-{n}.tmp", std::process::id());
    file.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An account folder in a temporary folder, and the home folder beside it.
    fn account() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let (dir, home) = (tmp.path().join("work"), tmp.path().join("home"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        (tmp, dir, home)
    }

    fn state_of(dir: &Path, home: &Path) -> (InstructionsState, Option<String>) {
        let found = state(dir.to_str().unwrap(), Some(home)).unwrap();
        assert_eq!(found.config_dir, dir.to_str().unwrap());
        (found.state, found.error)
    }

    /// The names in `dir`, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(dir).unwrap();
        let mut names: Vec<_> = entries
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn what_hive_writes_is_the_import_line_alone() {
        assert_eq!(CONTENT, format!("{LINE}\n").as_bytes());
    }

    #[test]
    fn a_missing_file_is_made_once_holding_the_import() {
        let (_tmp, dir, home) = account();
        let file = dir.join(FILE);
        assert_eq!(state_of(&dir, &home), (InstructionsState::Missing, None));
        assert!(ensure(&dir, Some(&home)).unwrap());
        assert_eq!(std::fs::read(&file).unwrap(), b"@~/.claude/CLAUDE.md\n");
        assert_eq!(state_of(&dir, &home), (InstructionsState::Imported, None));
        // Once: the second time finds it there.
        std::fs::write(&file, "changed").unwrap();
        assert!(!ensure(&dir, Some(&home)).unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "changed");
        assert_eq!(names(&dir), [FILE]);
        // Without a home folder too.
        let (_tmp, dir, _) = account();
        assert!(ensure(&dir, None).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn the_file_made_is_private_and_the_folder_keeps_its_mode() {
        use std::os::unix::fs::PermissionsExt;
        let (_tmp, dir, home) = account();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o750)).unwrap();
        ensure(&dir, Some(&home)).unwrap();
        assert_eq!(mode(&dir.join(FILE)), 0o600);
        assert_eq!(mode(&dir), 0o750);
    }

    #[cfg(unix)]
    #[test]
    fn an_existing_file_is_left_as_it_is_bytes_and_mode() {
        use std::os::unix::fs::PermissionsExt;
        let (_tmp, dir, home) = account();
        let file = dir.join(FILE);
        std::fs::write(&file, "# Mine\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!ensure(&dir, Some(&home)).unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "# Mine\n");
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o644);
        assert_eq!(state_of(&dir, &home), (InstructionsState::Without, None));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_never_written_through_and_its_target_stays_untouched() {
        let (tmp, dir, home) = account();
        let (file, target) = (dir.join(FILE), tmp.path().join("target.md"));
        std::fs::write(&target, "theirs\n").unwrap();
        std::os::unix::fs::symlink(&target, &file).unwrap();
        assert!(!ensure(&dir, Some(&home)).unwrap());
        let refused = add(&dir, Some(&home)).unwrap_err();
        let why = format!(
            "{} is a link: add {LINE} to the file it leads to",
            file.display()
        );
        assert_eq!(refused, why);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "theirs\n");
        assert!(file.symlink_metadata().unwrap().file_type().is_symlink());
        // Read through it, as Claude Code reads it.
        assert_eq!(state_of(&dir, &home), (InstructionsState::Link, None));
        std::fs::write(&target, "x\n@~/.claude/CLAUDE.md\n").unwrap();
        assert_eq!(state_of(&dir, &home), (InstructionsState::Imported, None));
        // A link to nothing: nothing made where it leads.
        std::fs::remove_file(&target).unwrap();
        assert!(!ensure(&dir, Some(&home)).unwrap());
        assert!(!target.exists());
        assert_eq!(state_of(&dir, &home), (InstructionsState::Link, None));
    }

    #[cfg(unix)]
    #[test]
    fn a_fifo_is_refused_without_waiting_for_a_writer() {
        let (tmp, dir, home) = account();
        let file = dir.join(FILE);
        nix::unistd::mkfifo(&file, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
        assert!(!ensure(&dir, Some(&home)).unwrap());
        let why = Some("not a regular file".to_owned());
        assert_eq!(state_of(&dir, &home), (InstructionsState::Unreadable, why));
        let refused = add(&dir, Some(&home)).unwrap_err();
        let why = format!("Cannot read {}: not a regular file", file.display());
        assert_eq!(refused, why);
        // Nor through a link to it.
        let (other, link) = (
            tmp.path().join("other"),
            tmp.path().join("other").join(FILE),
        );
        std::fs::create_dir(&other).unwrap();
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert_eq!(state_of(&other, &home), (InstructionsState::Link, None));
    }

    #[cfg(unix)]
    #[test]
    fn the_users_own_claude_folder_is_skipped_by_any_path() {
        let (tmp, _, home) = account();
        let global = home.join(".claude");
        let alias = tmp.path().join("alias");
        std::os::unix::fs::symlink(&global, &alias).unwrap();
        for dir in [&global, &alias] {
            assert!(is_global(dir, Some(&home)));
            assert!(!ensure(dir, Some(&home)).unwrap());
            assert_eq!(state(dir.to_str().unwrap(), Some(&home)), None);
            let refused = add(dir, Some(&home)).unwrap_err();
            assert_eq!(refused, format!("{} is ~/.claude itself", dir.display()));
        }
        assert!(!global.join(FILE).exists());
        // Spelled so, even before it exists.
        let empty = tmp.path().join("empty");
        assert!(is_global(&empty.join(".claude"), Some(&empty)));
        // Another folder, or no home folder, is an account's own.
        assert!(!is_global(tmp.path(), Some(&home)));
        assert!(!is_global(&global, None));
        assert!(!is_global(&tmp.path().join("missing"), Some(&empty)));
    }

    #[cfg(unix)]
    #[test]
    fn the_button_adds_the_line_at_the_top_keeping_the_rest_and_the_mode() {
        use std::os::unix::fs::PermissionsExt;
        let (_tmp, dir, home) = account();
        let file = dir.join(FILE);
        std::fs::write(&file, "# Mine\nrule\n").unwrap();
        // Group-writable, which the umask would take off a new file.
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o664)).unwrap();
        add(&dir, Some(&home)).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, "@~/.claude/CLAUDE.md\n# Mine\nrule\n");
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o664);
        assert_eq!(names(&dir), [FILE]);
        assert_eq!(state_of(&dir, &home), (InstructionsState::Imported, None));
        // Importing already: nothing changes.
        std::fs::write(&file, "a\n  @~/.claude/CLAUDE.md\n").unwrap();
        add(&dir, Some(&home)).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "a\n  @~/.claude/CLAUDE.md\n"
        );
        // None there: made, as at the start.
        std::fs::remove_file(&file).unwrap();
        add(&dir, Some(&home)).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), CONTENT);
        // An empty one gets the line alone.
        std::fs::write(&file, "").unwrap();
        add(&dir, Some(&home)).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), CONTENT);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_replaced_is_left_as_it_was() {
        use std::os::unix::fs::PermissionsExt;
        let (_tmp, dir, home) = account();
        let file = dir.join(FILE);
        std::fs::write(&file, "# Mine\n").unwrap();
        // A folder nothing new can be made in, but by root, which writes anywhere.
        let root = nix::unistd::geteuid().is_root();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        let refused = add(&dir, Some(&home));
        // Writable again before anything can fail, so the folder can be removed.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(refused.is_ok(), root);
        let why = format!("Cannot write {}: ", file.display());
        assert!(
            refused
                .err()
                .is_none_or(|refused| refused.starts_with(&why))
        );
        let added: &[u8] = if root { CONTENT } else { &[] };
        let left = [added, b"# Mine\n"].concat();
        assert_eq!(std::fs::read(&file).unwrap(), left);
        assert_eq!(names(&dir), [FILE]);
    }

    #[test]
    fn a_line_that_imports_the_users_file_by_any_path_counts() {
        let home = Path::new("/home/me");
        let dir = Path::new("/home/me/.claude-work");
        let counts = |text: &str| imports(text.as_bytes(), dir, Some(home));
        for text in [
            "@~/.claude/CLAUDE.md",
            "  @~/.claude/CLAUDE.md \r\n",
            "# Mine\n\t@~/.claude/CLAUDE.md\nmore",
            // Absolute, from the account's folder, or through `.` and `..`.
            "@/home/me/.claude/CLAUDE.md",
            "@../.claude/CLAUDE.md",
            "@~/./.claude/x/../CLAUDE.md",
        ] {
            assert!(counts(text), "{text:?}");
        }
        for text in [
            "",
            "@",
            "see @~/.claude/CLAUDE.md",
            "@~/.claude/CLAUDE.md and more",
            "@~/.claude/CLAUDE.md.bak",
            "@/home/other/.claude/CLAUDE.md",
            "@.claude/CLAUDE.md",
            // Claude Code expands no variable.
            "@$HOME/.claude/CLAUDE.md",
            "~/.claude/CLAUDE.md",
        ] {
            assert!(!counts(text), "{text:?}");
        }
        // A space in the path is written `\ `.
        let spaced = Path::new("/Users/me too");
        let named = "@/Users/me\\ too/.claude/CLAUDE.md";
        assert!(imports(named.as_bytes(), dir, Some(spaced)));
        assert!(!imports(
            b"@/Users/me too/.claude/CLAUDE.md",
            dir,
            Some(spaced)
        ));
        // Without a home folder, the line alone.
        assert!(imports(LINE.as_bytes(), dir, None));
        assert!(!imports(b"@/home/me/.claude/CLAUDE.md", dir, None));
    }

    #[test]
    fn an_import_inside_a_fenced_code_block_does_not_count() {
        let dir = Path::new("/home/me/.claude-work");
        let counts = |text: &str| imports(text.as_bytes(), dir, Some(Path::new("/home/me")));
        for text in [
            "```\n@~/.claude/CLAUDE.md\n```\n",
            "  ~~~ md\n@~/.claude/CLAUDE.md\n",
            // A fence of the other kind closes nothing.
            "```\n~~~\n@~/.claude/CLAUDE.md\n~~~\n```\n",
            "~~~\n```\n@~/.claude/CLAUDE.md\n",
        ] {
            assert!(!counts(text), "{text:?}");
        }
        for text in [
            "```\ncode\n```\n@~/.claude/CLAUDE.md\n",
            "~~~\n~~~\n@~/.claude/CLAUDE.md",
            // Two backticks are no fence.
            "``\n@~/.claude/CLAUDE.md\n",
        ] {
            assert!(counts(text), "{text:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_path_through_a_link_to_the_users_file_counts() {
        let (tmp, dir, home) = account();
        std::fs::write(home.join(".claude").join(FILE), "# Everywhere\n").unwrap();
        let alias = tmp.path().join("alias");
        std::os::unix::fs::symlink(home.join(".claude"), &alias).unwrap();
        let line = format!("@{}", alias.join(FILE).display());
        assert!(imports(line.as_bytes(), &dir, Some(&home)));
        std::fs::write(dir.join(FILE), format!("# Mine\n{line}\n")).unwrap();
        assert_eq!(state_of(&dir, &home), (InstructionsState::Imported, None));
        // Another file by such a path does not.
        let other = format!("@{}", alias.join("other.md").display());
        std::fs::write(alias.join("other.md"), "").unwrap();
        assert!(!imports(other.as_bytes(), &dir, Some(&home)));
        // A link to it named `CLAUDE.md` in any case counts; by another name it does not (the
        // button then adds the line, read twice, which does no harm).
        let links = dir.join("links");
        std::fs::create_dir(&links).unwrap();
        let link = |name: &str| {
            std::os::unix::fs::symlink(home.join(".claude").join(FILE), links.join(name)).unwrap();
        };
        link("claude.md");
        assert!(imports(b"@links/claude.md", &dir, Some(&home)));
        link("mine.md");
        assert!(!imports(b"@links/mine.md", &dir, Some(&home)));
        // Nor does one when the user's file is not there to compare with.
        std::fs::remove_file(home.join(".claude").join(FILE)).unwrap();
        assert!(!imports(line.as_bytes(), &dir, Some(&home)));
    }

    #[cfg(unix)]
    #[test]
    fn a_claude_md_that_is_the_users_own_file_reads_it_already() {
        use std::os::unix::fs::MetadataExt;
        let (_tmp, dir, home) = account();
        let global = home.join(".claude").join(FILE);
        std::fs::write(&global, "# Everywhere\n").unwrap();
        let file = dir.join(FILE);
        // A link to it: never told to import it into itself.
        std::os::unix::fs::symlink(&global, &file).unwrap();
        assert_eq!(state_of(&dir, &home), (InstructionsState::Imported, None));
        add(&dir, Some(&home)).unwrap();
        assert!(file.symlink_metadata().unwrap().file_type().is_symlink());
        // A hard link to it: the click leaves it one file.
        let (_other, dir, _) = account();
        let file = dir.join(FILE);
        std::fs::hard_link(&global, &file).unwrap();
        assert_eq!(state_of(&dir, &home), (InstructionsState::Imported, None));
        add(&dir, Some(&home)).unwrap();
        let ino = |path: &Path| std::fs::metadata(path).unwrap().ino();
        assert_eq!(ino(&file), ino(&global));
        assert_eq!(std::fs::read_to_string(&global).unwrap(), "# Everywhere\n");
        // A copy of it is a file of its own.
        std::fs::remove_file(&file).unwrap();
        std::fs::copy(&global, &file).unwrap();
        assert_eq!(state_of(&dir, &home), (InstructionsState::Without, None));
    }

    #[test]
    fn a_file_too_large_is_unreadable_and_left_alone() {
        let (_tmp, dir, home) = account();
        let file = dir.join(FILE);
        // 1 MiB.
        let most = 1024 * 1024;
        assert_eq!(READ_LIMIT, most as u64);
        std::fs::write(&file, "x".repeat(most)).unwrap();
        assert_eq!(state_of(&dir, &home), (InstructionsState::Without, None));
        std::fs::write(&file, "x".repeat(most + 1)).unwrap();
        let why = format!("input larger than {READ_LIMIT} bytes");
        assert_eq!(
            state_of(&dir, &home),
            (InstructionsState::Unreadable, Some(why))
        );
        let refused = add(&dir, Some(&home)).unwrap_err();
        assert!(refused.starts_with("Cannot read "), "{refused}");
        assert_eq!(std::fs::metadata(&file).unwrap().len(), READ_LIMIT + 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_is_not_there_or_not_a_folder_is_said() {
        let (tmp, _, home) = account();
        let missing = tmp.path().join("missing");
        let err = ensure(&missing, Some(&home)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        let gone = (
            InstructionsState::Unreadable,
            Some("the folder is gone".to_owned()),
        );
        assert_eq!(state_of(&missing, &home), gone);
        let refused = add(&missing, Some(&home)).unwrap_err();
        let file = missing.join(FILE);
        assert!(
            refused.starts_with(&format!("Cannot make {}: ", file.display())),
            "{refused}"
        );
        // A file where the folder should be.
        let plain = tmp.path().join("plain");
        std::fs::write(&plain, "").unwrap();
        let (state, why) = state_of(&plain, &home);
        assert_eq!(state, InstructionsState::Unreadable);
        assert!(why.is_some());
        let refused = add(&plain, Some(&home)).unwrap_err();
        let file = plain.join(FILE);
        assert!(
            refused.starts_with(&format!("Cannot read {}: ", file.display())),
            "{refused}"
        );
    }

    #[test]
    fn a_failed_write_leaves_nothing_behind() {
        let (_tmp, dir, _) = account();
        let file = dir.join(FILE);
        let failed = create_with(&file, 0o600, &|_| Err(io::Error::other("full")));
        assert_eq!(failed.unwrap_err().to_string(), "full");
        assert!(!file.exists());
        // A replace whose rename fails (a folder with something in it is there).
        std::fs::create_dir_all(file.join("inner")).unwrap();
        assert!(replace(&file, b"x", 0o600).is_err());
        assert_eq!(names(&dir), [FILE]);
        // Each temporary file its own name.
        assert_ne!(temp_beside(&file), temp_beside(&file));
        assert_eq!(temp_beside(&file).parent(), Some(dir.as_path()));
    }
}
