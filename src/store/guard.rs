//! Single-instance guard.

use std::fs::{File, OpenOptions, TryLockError};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use crate::error::LaunchError;

use super::StateLocation;

/// An exclusive `flock` on `oxherd.lock`, held until the value is dropped or the process ends.
///
/// Only a held lock means "running": the file itself is never removed and its presence means
/// nothing. The OS drops the lock on any process end, so a crash never leaves a stale guard.
#[derive(Debug)]
pub struct InstanceGuard {
    /// Holds the lock; `Drop` unlocks it explicitly.
    file: File,
    pub path: PathBuf,
}

impl InstanceGuard {
    /// Take the lock without blocking (launch step 3).
    ///
    /// The lock file is created with mode `0600` when missing and is never truncated. Another
    /// holder is `AlreadyRunning`; an open failure or any other lock error is `GuardFailed`.
    pub fn acquire(location: &StateLocation) -> Result<Self, LaunchError> {
        let path = location.lock_file.clone();
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&path)
            .map_err(|source| LaunchError::GuardFailed {
                lock_path: path.clone(),
                source,
            })?;
        match file.try_lock() {
            Ok(()) => Ok(Self { file, path }),
            Err(TryLockError::WouldBlock) => Err(LaunchError::AlreadyRunning { lock_path: path }),
            Err(TryLockError::Error(source)) => Err(LaunchError::GuardFailed {
                lock_path: path,
                source,
            }),
        }
    }
}

impl Drop for InstanceGuard {
    /// Unlock explicitly instead of relying on the close: a child forked by another thread holds
    /// a copy of the descriptor until it execs, and closing ours alone would keep the lock held
    /// meanwhile. `LOCK_UN` releases the shared open file description at once.
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    fn location_in(tmp: &tempfile::TempDir) -> StateLocation {
        let location = StateLocation::new(tmp.path().join(".oxherd"));
        fs::create_dir_all(&location.dir).unwrap();
        location
    }

    #[test]
    fn a_second_acquire_while_the_first_is_alive_is_already_running() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location_in(&tmp);
        let first = InstanceGuard::acquire(&location).unwrap();

        let err = InstanceGuard::acquire(&location).unwrap_err();

        assert!(
            matches!(&err, LaunchError::AlreadyRunning { lock_path } if *lock_path == location.lock_file),
            "{err:?}"
        );
        drop(first);
    }

    #[test]
    fn acquire_succeeds_again_after_the_guard_is_dropped() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location_in(&tmp);
        drop(InstanceGuard::acquire(&location).unwrap());

        let again = InstanceGuard::acquire(&location).unwrap();

        assert_eq!(again.path, location.lock_file);
    }

    #[test]
    fn a_leftover_lock_file_without_a_holder_does_not_block() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location_in(&tmp);
        fs::write(&location.lock_file, b"").unwrap();

        assert!(InstanceGuard::acquire(&location).is_ok());
    }

    #[test]
    fn a_directory_at_the_lock_path_is_guard_failed() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location_in(&tmp);
        fs::create_dir(&location.lock_file).unwrap();

        let err = InstanceGuard::acquire(&location).unwrap_err();

        assert!(
            matches!(&err, LaunchError::GuardFailed { lock_path, .. } if *lock_path == location.lock_file),
            "{err:?}"
        );
    }

    #[test]
    fn the_lock_file_is_created_with_mode_0600() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location_in(&tmp);
        let _guard = InstanceGuard::acquire(&location).unwrap();

        let mode = fs::metadata(&location.lock_file)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn the_lock_file_is_not_truncated_or_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let location = location_in(&tmp);
        fs::write(&location.lock_file, b"keep").unwrap();

        drop(InstanceGuard::acquire(&location).unwrap());

        assert_eq!(fs::read(&location.lock_file).unwrap(), b"keep");
    }
}
