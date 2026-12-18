//! Atomic file writes.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// How far a write got. The hook of [`write_atomic`] is called after each step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteStep {
    TempCreated,
    TempWritten,
    TempFlushed,
    Renamed,
    DirFlushed,
}

/// Replace `dir/name` with `bytes` so that a stop at any point leaves either the old file or the
/// new one, never a partial one (contracts/state-store.md "Atomic write protocol").
///
/// The bytes go to `dir/<name>.tmp`, created with mode `0600` (a leftover temp file is removed
/// first, so it cannot keep an older mode), flushed, then renamed over `dir/name`; the directory
/// is flushed last. A directory flush that the file system does not support is ignored.
///
/// `hook` is called after each step. An error from it ends the write at once and leaves the disk
/// as it is, which reproduces a crash at that step in tests.
pub fn write_atomic(
    dir: &Path,
    name: &str,
    bytes: &[u8],
    hook: &mut dyn FnMut(WriteStep) -> io::Result<()>,
) -> io::Result<()> {
    let target = dir.join(name);
    let temp = dir.join(format!("{name}.tmp"));

    match fs::remove_file(&temp) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    hook(WriteStep::TempCreated)?;

    file.write_all(bytes)?;
    hook(WriteStep::TempWritten)?;

    file.sync_all()?;
    hook(WriteStep::TempFlushed)?;
    drop(file);

    fs::rename(&temp, &target)?;
    hook(WriteStep::Renamed)?;

    sync_dir(dir)?;
    hook(WriteStep::DirFlushed)
}

/// Flush the directory entry list of `dir`. A file system that does not support it is ignored.
pub(super) fn sync_dir(dir: &Path) -> io::Result<()> {
    match File::open(dir)?.sync_all() {
        Err(err)
            if !matches!(
                err.kind(),
                io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput
            ) =>
        {
            Err(err)
        }
        _ => Ok(()),
    }
}

/// A hook that never stops the write.
pub fn no_hook(_step: WriteStep) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{LoadOutcome, load};
    use std::os::unix::fs::PermissionsExt;

    const OLD: &[u8] = b"{\"version\":1,\"marker\":\"old\"}";
    const NEW: &[u8] = b"{\"version\":1,\"marker\":\"new\"}";

    fn mode_of(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    /// Writes `NEW` over a valid `OLD`, stopping (by hook error) right after `stop_after`.
    fn interrupted_write(dir: &Path, stop_after: WriteStep) {
        fs::write(dir.join("state.json"), OLD).unwrap();
        let result = write_atomic(dir, "state.json", NEW, &mut |step| {
            if step == stop_after {
                Err(io::Error::other("stopped"))
            } else {
                Ok(())
            }
        });
        assert_eq!(result.unwrap_err().to_string(), "stopped");
    }

    #[test]
    fn a_stop_after_any_step_leaves_a_valid_state_never_a_damaged_one() {
        let steps = [
            (WriteStep::TempCreated, OLD),
            (WriteStep::TempWritten, OLD),
            (WriteStep::TempFlushed, OLD),
            (WriteStep::Renamed, NEW),
            (WriteStep::DirFlushed, NEW),
        ];
        for (stop_after, expected) in steps {
            let tmp = tempfile::tempdir().unwrap();
            interrupted_write(tmp.path(), stop_after);

            let outcome = load(
                &tmp.path().join("state.json"),
                &tmp.path().join("worktrees"),
            );

            assert!(
                matches!(outcome, LoadOutcome::Valid(_)),
                "{stop_after:?}: {outcome:?}"
            );
            assert_eq!(
                fs::read(tmp.path().join("state.json")).unwrap(),
                expected,
                "{stop_after:?}"
            );
        }
    }

    #[test]
    fn a_stop_leaves_the_temp_file_in_place_without_cleanup() {
        let tmp = tempfile::tempdir().unwrap();
        interrupted_write(tmp.path(), WriteStep::TempWritten);
        assert_eq!(fs::read(tmp.path().join("state.json.tmp")).unwrap(), NEW);
    }

    #[test]
    fn the_hook_sees_every_step_in_order() {
        let tmp = tempfile::tempdir().unwrap();
        let mut seen = Vec::new();
        write_atomic(tmp.path(), "state.json", NEW, &mut |step| {
            seen.push(step);
            Ok(())
        })
        .unwrap();
        assert_eq!(
            seen,
            [
                WriteStep::TempCreated,
                WriteStep::TempWritten,
                WriteStep::TempFlushed,
                WriteStep::Renamed,
                WriteStep::DirFlushed,
            ]
        );
    }

    #[test]
    fn a_complete_write_leaves_no_temp_file_and_mode_0600() {
        let tmp = tempfile::tempdir().unwrap();
        write_atomic(tmp.path(), "state.json", NEW, &mut no_hook).unwrap();
        assert_eq!(fs::read(tmp.path().join("state.json")).unwrap(), NEW);
        assert!(!tmp.path().join("state.json.tmp").exists());
        assert_eq!(mode_of(&tmp.path().join("state.json")), 0o600);
    }

    #[test]
    fn a_leftover_temp_file_is_replaced_with_mode_0600() {
        let tmp = tempfile::tempdir().unwrap();
        let temp = tmp.path().join("state.json.tmp");
        fs::write(
            &temp,
            b"half written garbage that is longer than the new content",
        )
        .unwrap();
        fs::set_permissions(&temp, fs::Permissions::from_mode(0o644)).unwrap();

        write_atomic(tmp.path(), "state.json", NEW, &mut |step| {
            if step == WriteStep::TempCreated {
                assert_eq!(mode_of(&temp), 0o600);
                assert_eq!(fs::read(&temp).unwrap(), b"");
            }
            Ok(())
        })
        .unwrap();

        assert_eq!(fs::read(tmp.path().join("state.json")).unwrap(), NEW);
        assert!(!temp.exists());
    }

    #[test]
    fn a_missing_directory_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let result = write_atomic(&tmp.path().join("missing"), "state.json", NEW, &mut no_hook);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
    }
}
