//! Read-only directory inspection behind a trait (research P-06, P-08).

use std::fmt::Debug;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The four questions asked about a directory. Nothing here writes, renames, or deletes.
pub trait DirProbe: Debug {
    /// `realpath`: absolute, symlinks resolved, no `.` or `..`.
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf>;
    /// Whether `path` (symlinks followed) is a directory.
    fn metadata_is_dir(&self, path: &Path) -> io::Result<bool>;
    /// Opens the directory and reads its first entry, if there is one.
    fn list(&self, path: &Path) -> io::Result<()>;
    /// Whether `dir/.git` is a directory or a regular file (a symlink counts as what it points at).
    /// An absent entry is `Ok(false)`; any other error is returned.
    fn git_entry(&self, dir: &Path) -> io::Result<bool>;
}

/// A shared probe answers like the probe it points at, so one probe can serve both the launch
/// re-check and the main screen.
impl<T: DirProbe + ?Sized> DirProbe for Arc<T> {
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        (**self).canonicalize(path)
    }

    fn metadata_is_dir(&self, path: &Path) -> io::Result<bool> {
        (**self).metadata_is_dir(path)
    }

    fn list(&self, path: &Path) -> io::Result<()> {
        (**self).list(path)
    }

    fn git_entry(&self, dir: &Path) -> io::Result<bool> {
        (**self).git_entry(dir)
    }
}

/// The production probe, over `std::fs` only.
#[derive(Debug, Clone, Copy, Default)]
pub struct StdDirProbe;

impl DirProbe for StdDirProbe {
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        fs::canonicalize(path)
    }

    fn metadata_is_dir(&self, path: &Path) -> io::Result<bool> {
        fs::metadata(path).map(|meta| meta.is_dir())
    }

    fn list(&self, path: &Path) -> io::Result<()> {
        match fs::read_dir(path)?.next() {
            Some(entry) => entry.map(|_| ()),
            None => Ok(()),
        }
    }

    fn git_entry(&self, dir: &Path) -> io::Result<bool> {
        let entry = dir.join(".git");
        let meta = match fs::symlink_metadata(&entry) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(err) => return Err(err),
        };
        let meta = if meta.file_type().is_symlink() {
            match fs::metadata(&entry) {
                Ok(target) => target,
                // A dangling link points at nothing: not a repository.
                Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
                Err(err) => return Err(err),
            }
        } else {
            meta
        };
        Ok(meta.is_dir() || meta.is_file())
    }
}

#[cfg(test)]
pub(crate) mod fake {
    use super::*;
    use std::cell::RefCell;

    /// An `io::Error` that can be built again for every call.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct Fault {
        pub kind: io::ErrorKind,
        pub message: String,
    }

    impl Fault {
        pub(crate) fn new(kind: io::ErrorKind, message: &str) -> Self {
            Self {
                kind,
                message: message.to_string(),
            }
        }

        /// What the OS says for `EACCES`.
        pub(crate) fn denied() -> Self {
            Self::new(
                io::ErrorKind::PermissionDenied,
                "Permission denied (os error 13)",
            )
        }

        fn error(&self) -> io::Error {
            io::Error::new(self.kind, self.message.clone())
        }
    }

    /// A probe whose every call returns the configured result, and which records the paths it was
    /// asked about, in call order.
    #[derive(Debug)]
    pub(crate) struct ScriptedProbe {
        pub canonicalize: Result<PathBuf, Fault>,
        pub metadata_is_dir: Result<bool, Fault>,
        pub list: Result<(), Fault>,
        pub git_entry: Result<bool, Fault>,
        pub canonicalized: RefCell<Vec<PathBuf>>,
    }

    impl ScriptedProbe {
        /// Every call succeeds: `path` canonicalizes to itself-like `canonical`, is a directory,
        /// lists, and is a repository.
        pub(crate) fn ok(canonical: &str) -> Self {
            Self {
                canonicalize: Ok(PathBuf::from(canonical)),
                metadata_is_dir: Ok(true),
                list: Ok(()),
                git_entry: Ok(true),
                canonicalized: RefCell::new(Vec::new()),
            }
        }
    }

    impl DirProbe for ScriptedProbe {
        fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
            self.canonicalized.borrow_mut().push(path.to_path_buf());
            self.canonicalize.clone().map_err(|fault| fault.error())
        }

        fn metadata_is_dir(&self, _path: &Path) -> io::Result<bool> {
            self.metadata_is_dir.clone().map_err(|fault| fault.error())
        }

        fn list(&self, _path: &Path) -> io::Result<()> {
            self.list.clone().map_err(|fault| fault.error())
        }

        fn git_entry(&self, _dir: &Path) -> io::Result<bool> {
            self.git_entry.clone().map_err(|fault| fault.error())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::{Fault, ScriptedProbe};
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn a_git_directory_is_a_repository() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join(".git")).unwrap();
        assert!(StdDirProbe.git_entry(tmp.path()).unwrap());
    }

    #[test]
    fn a_git_file_is_a_repository() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(".git"), "gitdir: /elsewhere\n").unwrap();
        assert!(StdDirProbe.git_entry(tmp.path()).unwrap());
    }

    #[test]
    fn a_git_symlink_to_a_directory_is_a_repository() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("real-git")).unwrap();
        symlink("real-git", tmp.path().join(".git")).unwrap();
        assert!(StdDirProbe.git_entry(tmp.path()).unwrap());
    }

    #[test]
    fn a_dangling_git_symlink_is_not_a_repository() {
        let tmp = tempfile::tempdir().unwrap();
        symlink("nowhere", tmp.path().join(".git")).unwrap();
        assert!(!StdDirProbe.git_entry(tmp.path()).unwrap());
    }

    #[test]
    fn no_git_entry_is_not_a_repository() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(!StdDirProbe.git_entry(tmp.path()).unwrap());
    }

    #[test]
    fn a_subdirectory_of_a_repository_is_not_one() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join(".git")).unwrap();
        fs::create_dir(tmp.path().join("sub")).unwrap();
        assert!(!StdDirProbe.git_entry(&tmp.path().join("sub")).unwrap());
    }

    #[test]
    fn a_missing_directory_is_not_a_repository() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(!StdDirProbe.git_entry(&tmp.path().join("gone")).unwrap());
    }

    #[test]
    fn listing_an_empty_directory_succeeds() {
        let tmp = tempfile::tempdir().unwrap();
        StdDirProbe.list(tmp.path()).unwrap();
        fs::write(tmp.path().join("f"), "x").unwrap();
        StdDirProbe.list(tmp.path()).unwrap();
    }

    #[test]
    fn listing_a_missing_directory_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let err = StdDirProbe.list(&tmp.path().join("gone")).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn canonicalize_resolves_symlinks_and_dots() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        fs::create_dir(root.join("api")).unwrap();
        symlink(root.join("api"), root.join("link")).unwrap();
        let resolved = StdDirProbe
            .canonicalize(&root.join("x/../link/."))
            .unwrap_err();
        assert_eq!(resolved.kind(), io::ErrorKind::NotFound);
        let resolved = StdDirProbe
            .canonicalize(&root.join("link/./../api"))
            .unwrap();
        assert_eq!(resolved, root.join("api"));
    }

    #[test]
    fn metadata_is_dir_follows_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("d")).unwrap();
        fs::write(tmp.path().join("f"), "x").unwrap();
        symlink("d", tmp.path().join("l")).unwrap();
        assert!(StdDirProbe.metadata_is_dir(&tmp.path().join("d")).unwrap());
        assert!(StdDirProbe.metadata_is_dir(&tmp.path().join("l")).unwrap());
        assert!(!StdDirProbe.metadata_is_dir(&tmp.path().join("f")).unwrap());
    }

    #[test]
    fn the_scripted_probe_returns_what_it_was_given_and_records_canonicalize() {
        let mut probe = ScriptedProbe::ok("/canonical/api");
        probe.list = Err(Fault::denied());
        probe.git_entry = Ok(false);

        assert_eq!(
            probe.canonicalize(Path::new("/in")).unwrap(),
            PathBuf::from("/canonical/api")
        );
        assert!(probe.metadata_is_dir(Path::new("/x")).unwrap());
        let err = probe.list(Path::new("/x")).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(err.to_string(), "Permission denied (os error 13)");
        assert!(!probe.git_entry(Path::new("/x")).unwrap());
        assert_eq!(*probe.canonicalized.borrow(), [PathBuf::from("/in")]);
    }
}
