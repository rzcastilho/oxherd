//! The main session's folder under the state root: creating it and writing its files atomically
//! (feature 023, research MS-04, MS-09).

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use super::atomic::{WriteStep, no_hook, sync_dir, write_atomic};
use super::prepare;

/// The instruction file Claude Code reads, and the one other tools read. Both hold the same bytes.
const CLAUDE_FILE: &str = "CLAUDE.md";
const AGENTS_FILE: &str = "AGENTS.md";

/// A step of the main folder that did not work: the path it concerned, and the OS error.
#[derive(Debug)]
pub struct MainFolderError {
    pub path: PathBuf,
    pub source: io::Error,
}

impl fmt::Display for MainFolderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.source)
    }
}

impl std::error::Error for MainFolderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// What a create writes into the main folder (`contracts/main-folder.md` §2).
#[derive(Debug, Clone, Copy)]
pub struct MainFiles<'a> {
    /// The text of `CLAUDE.md` and of `AGENTS.md`: both files hold these same bytes.
    pub managed: &'a str,
    /// The permission file of the chosen tool, as `(path from the folder, text)`; `None` when the
    /// tool has none.
    pub permission: Option<(&'a str, &'a str)>,
    /// Files written only when missing, as `(name, text)`.
    pub kept: &'a [(&'a str, &'a str)],
}

/// Make the main folder exist and be private: created `0700` when missing, group and other bits
/// cleared on an existing one. Missing parents get default modes.
pub fn prepare_main_folder(dir: &Path) -> Result<(), MainFolderError> {
    prepare(dir).map_err(|source| MainFolderError {
        path: dir.to_path_buf(),
        source,
    })
}

/// Replace `dir/name` with `bytes`, whole or not at all, with mode `0600` (temp file, flush,
/// rename, folder flush).
pub fn write_managed(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), MainFolderError> {
    write_managed_with(dir, name, bytes, &mut no_hook)
}

/// [`write_managed`] with a hook after each step, so a test can stop it where it likes.
fn write_managed_with(
    dir: &Path,
    name: &str,
    bytes: &[u8],
    hook: &mut dyn FnMut(WriteStep) -> io::Result<()>,
) -> Result<(), MainFolderError> {
    write_atomic(dir, name, bytes, hook).map_err(|source| {
        // A stop leaves the old file or the new one; the temp file of the stop is not kept.
        let _ = fs::remove_file(dir.join(format!("{name}.tmp")));
        MainFolderError {
            path: dir.join(name),
            source,
        }
    })
}

/// Write `dir/name` with `bytes` and mode `0600` only when it does not exist, whole, and never
/// over a file that is there or appears meanwhile (research MS-09).
pub fn write_if_missing(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), MainFolderError> {
    write_if_missing_with(dir, name, bytes, &mut no_hook)
}

/// [`write_if_missing`] with a hook after each step. `TempCreated`, `TempWritten` and
/// `TempFlushed` come before the publish; `Renamed` is the publish by link, and `DirFlushed` ends
/// the write.
fn write_if_missing_with(
    dir: &Path,
    name: &str,
    bytes: &[u8],
    hook: &mut dyn FnMut(WriteStep) -> io::Result<()>,
) -> Result<(), MainFolderError> {
    let target = dir.join(name);
    let temp = dir.join(format!("{name}.tmp"));
    let failed = |source: io::Error| MainFolderError {
        path: target.clone(),
        source,
    };
    let published = prepare_and_publish(&temp, &target, bytes, hook);
    // The temp file goes in every case: it is the half-made file, or the second name of a file that
    // is now published.
    let removed = match fs::remove_file(&temp) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    };
    published.map_err(failed)?;
    removed.map_err(failed)?;
    sync_dir(dir).map_err(failed)?;
    hook(WriteStep::DirFlushed).map_err(failed)
}

/// Write `bytes` into `temp` and link it as `target`. A `target` that exists is not an error.
fn prepare_and_publish(
    temp: &Path,
    target: &Path,
    bytes: &[u8],
    hook: &mut dyn FnMut(WriteStep) -> io::Result<()>,
) -> io::Result<()> {
    // A leftover temp file is removed first, so it cannot keep an older mode.
    match fs::remove_file(temp) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
        _ => {}
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(temp)?;
    hook(WriteStep::TempCreated)?;
    file.write_all(bytes)?;
    hook(WriteStep::TempWritten)?;
    file.sync_all()?;
    hook(WriteStep::TempFlushed)?;
    drop(file);
    match fs::hard_link(temp, target) {
        Ok(()) => hook(WriteStep::Renamed),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(err) => Err(err),
    }
}

/// The writes of a create, in the order of research MS-08 steps 2 to 4, stopping at the first
/// failure: the folder, `CLAUDE.md` and `AGENTS.md` (the same bytes), the permission file (its
/// folder `0700`), then each kept file when it is missing. Nothing outside `dir` is written.
pub fn write_for_create(dir: &Path, files: &MainFiles<'_>) -> Result<(), MainFolderError> {
    prepare_main_folder(dir)?;
    write_managed(dir, CLAUDE_FILE, files.managed.as_bytes())?;
    write_managed(dir, AGENTS_FILE, files.managed.as_bytes())?;
    if let Some((path, text)) = files.permission {
        let file = dir.join(path);
        let folder = file.parent().unwrap_or(dir);
        if folder != dir {
            prepare(folder).map_err(|source| MainFolderError {
                path: folder.to_path_buf(),
                source,
            })?;
        }
        let name = file
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(path);
        write_managed(folder, name, text.as_bytes())?;
    }
    for (name, text) in files.kept {
        write_if_missing(dir, name, text.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::WriteStep;
    use std::cell::RefCell;
    use std::fs;
    use std::io;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    fn mode_of(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    /// The names inside `dir`, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// A folder `main` inside a fresh temp folder, which stands for `StateLocation.main`.
    fn main_under(tmp: &tempfile::TempDir) -> PathBuf {
        tmp.path().join("root").join("main")
    }

    fn stop_at(step: WriteStep) -> impl FnMut(WriteStep) -> io::Result<()> {
        move |reached| {
            if reached == step {
                Err(io::Error::other("disk full"))
            } else {
                Ok(())
            }
        }
    }

    // ---- prepare_main_folder (MS-04, contracts/main-folder.md §1) ----

    #[test]
    fn prepare_creates_a_missing_folder_with_mode_0700_and_its_parents() {
        let tmp = tempfile::tempdir().unwrap();
        let main = main_under(&tmp);

        prepare_main_folder(&main).unwrap();

        assert!(main.is_dir());
        assert_eq!(mode_of(&main), 0o700);
    }

    #[test]
    fn prepare_clears_the_group_and_other_bits_of_an_existing_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let main = tmp.path().join("main");
        fs::create_dir(&main).unwrap();
        fs::set_permissions(&main, fs::Permissions::from_mode(0o755)).unwrap();

        prepare_main_folder(&main).unwrap();

        assert_eq!(mode_of(&main), 0o700);
    }

    #[test]
    fn prepare_keeps_the_files_of_an_existing_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let main = tmp.path().join("main");
        fs::create_dir(&main).unwrap();
        fs::write(main.join("POLICY.md"), b"mine").unwrap();

        prepare_main_folder(&main).unwrap();

        assert_eq!(fs::read(main.join("POLICY.md")).unwrap(), b"mine");
    }

    #[test]
    fn prepare_fails_naming_the_path_when_it_is_a_regular_file() {
        let tmp = tempfile::tempdir().unwrap();
        let main = tmp.path().join("main");
        fs::write(&main, b"x").unwrap();

        let err = prepare_main_folder(&main).unwrap_err();

        assert_eq!(err.path, main);
        assert_eq!(err.source.kind(), io::ErrorKind::NotADirectory);
        assert!(err.to_string().contains(main.to_str().unwrap()), "{err}");
        assert_eq!(fs::read(&main).unwrap(), b"x");
    }

    // ---- write_managed (MS-08) ----

    #[test]
    fn write_managed_creates_the_file_with_mode_0600_and_leaves_no_temp_file() {
        let tmp = tempfile::tempdir().unwrap();

        write_managed(tmp.path(), "CLAUDE.md", b"text").unwrap();

        assert_eq!(fs::read(tmp.path().join("CLAUDE.md")).unwrap(), b"text");
        assert_eq!(mode_of(&tmp.path().join("CLAUDE.md")), 0o600);
        assert_eq!(names(tmp.path()), ["CLAUDE.md"]);
    }

    #[test]
    fn write_managed_replaces_an_existing_file_whatever_its_mode() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("CLAUDE.md");
        fs::write(&file, b"edited by hand").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();

        write_managed(tmp.path(), "CLAUDE.md", b"fresh").unwrap();

        assert_eq!(fs::read(&file).unwrap(), b"fresh");
        assert_eq!(mode_of(&file), 0o600);
    }

    #[test]
    fn a_failing_write_step_leaves_no_partial_file_under_the_final_name() {
        for step in [
            WriteStep::TempCreated,
            WriteStep::TempWritten,
            WriteStep::TempFlushed,
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let file = tmp.path().join("CLAUDE.md");

            let err = write_managed_with(tmp.path(), "CLAUDE.md", b"new", &mut stop_at(step))
                .unwrap_err();

            assert_eq!(err.path, file, "{step:?}");
            assert_eq!(err.source.to_string(), "disk full", "{step:?}");
            assert!(!file.exists(), "{step:?}");

            // With an old file in place, a stop before the rename leaves the old bytes.
            fs::write(&file, b"old").unwrap();
            write_managed_with(tmp.path(), "CLAUDE.md", b"new", &mut stop_at(step)).unwrap_err();
            assert_eq!(fs::read(&file).unwrap(), b"old", "{step:?}");
        }
    }

    // ---- write_if_missing (MS-09) ----

    #[test]
    fn write_if_missing_writes_a_missing_file_with_mode_0600_and_leaves_no_temp_file() {
        let tmp = tempfile::tempdir().unwrap();

        write_if_missing(tmp.path(), "POLICY.md", b"default").unwrap();

        assert_eq!(fs::read(tmp.path().join("POLICY.md")).unwrap(), b"default");
        assert_eq!(mode_of(&tmp.path().join("POLICY.md")), 0o600);
        assert_eq!(names(tmp.path()), ["POLICY.md"]);
    }

    #[test]
    fn write_if_missing_keeps_an_existing_file_byte_for_byte_and_removes_its_temp_file() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("POLICY.md");
        fs::write(&file, b"edited \xc3\xa9 by hand").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();

        write_if_missing(tmp.path(), "POLICY.md", b"default").unwrap();

        assert_eq!(fs::read(&file).unwrap(), b"edited \xc3\xa9 by hand");
        assert_eq!(mode_of(&file), 0o640);
        assert_eq!(names(tmp.path()), ["POLICY.md"]);
    }

    #[test]
    fn write_if_missing_keeps_an_empty_existing_file() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("LEARNINGS.md"), b"").unwrap();

        write_if_missing(tmp.path(), "LEARNINGS.md", b"header").unwrap();

        assert_eq!(fs::read(tmp.path().join("LEARNINGS.md")).unwrap(), b"");
    }

    #[test]
    fn a_file_that_appears_between_the_check_and_the_publish_is_kept_and_is_success() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("LEARNINGS.md");
        let steps = RefCell::new(Vec::new());

        write_if_missing_with(tmp.path(), "LEARNINGS.md", b"header", &mut |step| {
            steps.borrow_mut().push(step);
            if step == WriteStep::TempFlushed {
                // The agent wrote its notes after the temp file was ready and before the publish.
                fs::write(&file, b"notes").unwrap();
            }
            Ok(())
        })
        .unwrap();

        assert_eq!(fs::read(&file).unwrap(), b"notes");
        assert_eq!(names(tmp.path()), ["LEARNINGS.md"]);
        assert!(steps.borrow().contains(&WriteStep::TempFlushed));
    }

    #[test]
    fn a_failing_step_leaves_neither_the_final_file_nor_a_temp_file() {
        for step in [
            WriteStep::TempCreated,
            WriteStep::TempWritten,
            WriteStep::TempFlushed,
        ] {
            let tmp = tempfile::tempdir().unwrap();

            let err = write_if_missing_with(tmp.path(), "POLICY.md", b"d", &mut stop_at(step))
                .unwrap_err();

            assert_eq!(err.path, tmp.path().join("POLICY.md"), "{step:?}");
            assert_eq!(err.source.to_string(), "disk full", "{step:?}");
            assert!(
                names(tmp.path()).is_empty(),
                "{step:?}: {:?}",
                names(tmp.path())
            );
        }
    }

    #[test]
    fn a_leftover_temp_file_does_not_stop_a_write() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("POLICY.md.tmp"), b"half").unwrap();

        write_if_missing(tmp.path(), "POLICY.md", b"default").unwrap();

        assert_eq!(fs::read(tmp.path().join("POLICY.md")).unwrap(), b"default");
        assert_eq!(names(tmp.path()), ["POLICY.md"]);
    }

    #[test]
    fn write_if_missing_fails_naming_the_file_when_the_folder_is_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("gone");

        let err = write_if_missing(&folder, "POLICY.md", b"d").unwrap_err();

        assert_eq!(err.path, folder.join("POLICY.md"));
        assert_eq!(err.source.kind(), io::ErrorKind::NotFound);
    }

    // ---- write_for_create (MS-08 steps 2 to 4) ----

    const MANAGED: &str = "managed text é";
    const POLICY: &str = "policy default";
    const LEARNINGS: &str = "learnings header";

    fn files<'a>(permission: Option<(&'a str, &'a str)>) -> MainFiles<'a> {
        MainFiles {
            managed: MANAGED,
            permission,
            kept: &[("POLICY.md", POLICY), ("LEARNINGS.md", LEARNINGS)],
        }
    }

    #[test]
    fn a_create_writes_the_folder_the_managed_files_the_permission_file_and_the_kept_files() {
        let tmp = tempfile::tempdir().unwrap();
        let main = main_under(&tmp);

        write_for_create(
            &main,
            &files(Some((".claude/settings.json", "{\"permissions\":{}}\n"))),
        )
        .unwrap();

        assert_eq!(mode_of(&main), 0o700);
        assert_eq!(
            names(&main),
            [
                ".claude",
                "AGENTS.md",
                "CLAUDE.md",
                "LEARNINGS.md",
                "POLICY.md"
            ]
        );
        let claude = fs::read(main.join("CLAUDE.md")).unwrap();
        assert_eq!(claude, MANAGED.as_bytes());
        assert_eq!(fs::read(main.join("AGENTS.md")).unwrap(), claude);
        assert_eq!(mode_of(&main.join(".claude")), 0o700);
        assert_eq!(
            fs::read_to_string(main.join(".claude/settings.json")).unwrap(),
            "{\"permissions\":{}}\n"
        );
        assert_eq!(names(&main.join(".claude")), ["settings.json"]);
        assert_eq!(fs::read_to_string(main.join("POLICY.md")).unwrap(), POLICY);
        assert_eq!(
            fs::read_to_string(main.join("LEARNINGS.md")).unwrap(),
            LEARNINGS
        );
        for name in [
            "CLAUDE.md",
            "AGENTS.md",
            ".claude/settings.json",
            "POLICY.md",
            "LEARNINGS.md",
        ] {
            assert_eq!(mode_of(&main.join(name)), 0o600, "{name}");
        }
    }

    #[test]
    fn a_create_without_a_permission_file_writes_no_claude_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let main = main_under(&tmp);

        write_for_create(&main, &files(None)).unwrap();

        assert_eq!(
            names(&main),
            ["AGENTS.md", "CLAUDE.md", "LEARNINGS.md", "POLICY.md"]
        );
    }

    #[test]
    fn a_create_writes_nothing_outside_the_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("state.json"), b"state").unwrap();
        let main = root.join("main");

        write_for_create(&main, &files(Some((".fake/permissions.json", "p\n")))).unwrap();

        assert_eq!(names(tmp.path()), ["root"]);
        assert_eq!(names(&root), ["main", "state.json"]);
        assert_eq!(fs::read(root.join("state.json")).unwrap(), b"state");
        assert_eq!(names(&main.join(".fake")), ["permissions.json"]);
    }

    #[test]
    fn a_create_rewrites_the_managed_files_and_keeps_the_kept_ones() {
        let tmp = tempfile::tempdir().unwrap();
        let main = main_under(&tmp);
        write_for_create(&main, &files(Some((".claude/settings.json", "old\n")))).unwrap();
        fs::write(main.join("CLAUDE.md"), b"edited").unwrap();
        fs::remove_file(main.join("AGENTS.md")).unwrap();
        fs::write(main.join("POLICY.md"), b"my policy").unwrap();
        fs::write(main.join("LEARNINGS.md"), b"my notes").unwrap();
        fs::write(main.join(".claude/settings.json"), b"edited").unwrap();

        write_for_create(&main, &files(Some((".claude/settings.json", "new\n")))).unwrap();

        assert_eq!(
            fs::read(main.join("CLAUDE.md")).unwrap(),
            MANAGED.as_bytes()
        );
        assert_eq!(
            fs::read(main.join("AGENTS.md")).unwrap(),
            MANAGED.as_bytes()
        );
        assert_eq!(
            fs::read(main.join(".claude/settings.json")).unwrap(),
            b"new\n"
        );
        assert_eq!(fs::read(main.join("POLICY.md")).unwrap(), b"my policy");
        assert_eq!(fs::read(main.join("LEARNINGS.md")).unwrap(), b"my notes");
    }

    #[test]
    fn a_create_fails_at_the_folder_before_any_file() {
        let tmp = tempfile::tempdir().unwrap();
        let main = main_under(&tmp);
        fs::create_dir_all(main.parent().unwrap()).unwrap();
        fs::write(&main, b"a file").unwrap();

        let err = write_for_create(&main, &files(None)).unwrap_err();

        assert_eq!(err.path, main);
        assert_eq!(fs::read(&main).unwrap(), b"a file");
    }

    #[test]
    fn a_create_stops_at_the_first_failing_step() {
        // A managed file that cannot be replaced: the second managed file, the permission file and
        // the kept files are not written.
        let tmp = tempfile::tempdir().unwrap();
        let main = main_under(&tmp);
        fs::create_dir_all(main.join("CLAUDE.md")).unwrap();

        let err =
            write_for_create(&main, &files(Some((".claude/settings.json", "p\n")))).unwrap_err();

        assert_eq!(err.path, main.join("CLAUDE.md"));
        assert_eq!(names(&main), ["CLAUDE.md"]);

        // A permission folder that is a file: the managed files are complete, the kept files are
        // not written.
        let tmp = tempfile::tempdir().unwrap();
        let main = main_under(&tmp);
        fs::create_dir_all(&main).unwrap();
        fs::write(main.join(".claude"), b"a file").unwrap();

        let err =
            write_for_create(&main, &files(Some((".claude/settings.json", "p\n")))).unwrap_err();

        assert_eq!(err.path, main.join(".claude"));
        assert_eq!(names(&main), [".claude", "AGENTS.md", "CLAUDE.md"]);
        assert_eq!(
            fs::read(main.join("CLAUDE.md")).unwrap(),
            MANAGED.as_bytes()
        );
        assert_eq!(
            fs::read(main.join("AGENTS.md")).unwrap(),
            MANAGED.as_bytes()
        );
    }

    #[test]
    fn a_kept_name_held_by_a_folder_counts_as_existing() {
        // The first kept name is held by a folder: it exists, so it is kept, and the second is
        // still written.
        let tmp = tempfile::tempdir().unwrap();
        let main = main_under(&tmp);
        fs::create_dir_all(main.join("POLICY.md")).unwrap();

        write_for_create(&main, &files(None)).unwrap();

        assert!(main.join("POLICY.md").is_dir());
        assert_eq!(
            fs::read_to_string(main.join("LEARNINGS.md")).unwrap(),
            LEARNINGS
        );
    }
}
