//! Read-only directory inspection behind a trait (research P-06, P-08).

use std::ffi::OsString;
use std::fmt::Debug;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One raw entry of a directory listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawEntry {
    /// The entry name as the OS returned it, not necessarily valid UTF-8.
    pub name: OsString,
    /// A directory, or a link that points at one. A file, a link to a file and a broken link are not.
    pub is_dir: bool,
}

/// The entries `read_entries` returned and whether the directory held more.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DirListing {
    pub entries: Vec<RawEntry>,
    /// The directory has items beyond the limit.
    pub more: bool,
}

/// The questions asked about a directory. Nothing here writes, renames, or deletes.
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
    /// Up to `limit` raw entries of `dir`, and whether more exist. The limit counts raw items,
    /// including ones that cannot be read.
    fn read_entries(&self, dir: &Path, limit: usize) -> io::Result<DirListing>;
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

    fn read_entries(&self, dir: &Path, limit: usize) -> io::Result<DirListing> {
        (**self).read_entries(dir, limit)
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

    fn read_entries(&self, dir: &Path, limit: usize) -> io::Result<DirListing> {
        let mut items = fs::read_dir(dir)?;
        let mut entries = Vec::new();
        for _ in 0..limit {
            let Some(item) = items.next() else {
                return Ok(DirListing {
                    entries,
                    more: false,
                });
            };
            // An item that vanished or cannot be read is dropped; it still used up one read.
            let Ok(item) = item else { continue };
            let Ok(file_type) = item.file_type() else {
                continue;
            };
            let is_dir = if file_type.is_symlink() {
                // A broken link, or one that cannot be followed, is not a directory.
                fs::metadata(item.path()).is_ok_and(|meta| meta.is_dir())
            } else {
                file_type.is_dir()
            };
            entries.push(RawEntry {
                name: item.file_name(),
                is_dir,
            });
        }
        let more = items.next().is_some();
        Ok(DirListing { entries, more })
    }
}

#[cfg(test)]
pub(crate) mod fake {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;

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
        pub read_entries: Result<DirListing, Fault>,
        /// The directories `read_entries` was asked about, in call order.
        pub listed: RefCell<Vec<PathBuf>>,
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
                read_entries: Ok(DirListing::default()),
                listed: RefCell::new(Vec::new()),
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

        fn read_entries(&self, dir: &Path, _limit: usize) -> io::Result<DirListing> {
            self.listed.borrow_mut().push(dir.to_path_buf());
            self.read_entries.clone().map_err(|fault| fault.error())
        }
    }

    /// What `PathProbe` answers for one path.
    #[derive(Debug, Clone)]
    struct PathAnswer {
        metadata_is_dir: Result<bool, Fault>,
        git_entry: Result<bool, Fault>,
    }

    /// A probe with a separate answer per path, for "one project missing, one present". A test
    /// can flip a path between passes with `set`. A path nobody configured is absent: not found,
    /// and not a repository. `canonicalize` and `list` are not part of an availability pass and
    /// answer `Unsupported`.
    #[derive(Debug, Default)]
    pub(crate) struct PathProbe {
        answers: RefCell<BTreeMap<PathBuf, PathAnswer>>,
        pub metadata_calls: Cell<usize>,
        pub git_calls: Cell<usize>,
        /// The paths `metadata_is_dir` was asked about, in call order.
        pub metadata_paths: RefCell<Vec<PathBuf>>,
    }

    impl PathProbe {
        pub(crate) fn new() -> Self {
            Self::default()
        }

        /// Replaces the answers for `path`.
        pub(crate) fn set(
            &self,
            path: impl Into<PathBuf>,
            metadata_is_dir: Result<bool, Fault>,
            git_entry: Result<bool, Fault>,
        ) {
            self.answers.borrow_mut().insert(
                path.into(),
                PathAnswer {
                    metadata_is_dir,
                    git_entry,
                },
            );
        }

        /// `path` is a directory, with or without a `.git` entry.
        pub(crate) fn set_present(&self, path: impl Into<PathBuf>, git: bool) {
            self.set(path, Ok(true), Ok(git));
        }

        /// `path` is gone.
        pub(crate) fn set_missing(&self, path: impl Into<PathBuf>) {
            let gone = Fault::new(
                io::ErrorKind::NotFound,
                "No such file or directory (os error 2)",
            );
            self.set(path, Err(gone), Ok(false));
        }

        /// Every call about `path` fails with `EACCES`.
        pub(crate) fn set_denied(&self, path: impl Into<PathBuf>) {
            self.set(path, Err(Fault::denied()), Err(Fault::denied()));
        }

        fn answer(&self, path: &Path) -> PathAnswer {
            self.answers
                .borrow()
                .get(path)
                .cloned()
                .unwrap_or_else(|| PathAnswer {
                    metadata_is_dir: Err(Fault::new(
                        io::ErrorKind::NotFound,
                        "No such file or directory (os error 2)",
                    )),
                    git_entry: Ok(false),
                })
        }
    }

    /// A test keeps its own handle on a probe it flips between passes.
    impl<T: DirProbe + ?Sized> DirProbe for std::rc::Rc<T> {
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

        fn read_entries(&self, dir: &Path, limit: usize) -> io::Result<DirListing> {
            (**self).read_entries(dir, limit)
        }
    }

    impl DirProbe for PathProbe {
        fn canonicalize(&self, _path: &Path) -> io::Result<PathBuf> {
            Err(io::ErrorKind::Unsupported.into())
        }

        fn metadata_is_dir(&self, path: &Path) -> io::Result<bool> {
            self.metadata_calls.set(self.metadata_calls.get() + 1);
            self.metadata_paths.borrow_mut().push(path.to_path_buf());
            self.answer(path)
                .metadata_is_dir
                .map_err(|fault| fault.error())
        }

        fn list(&self, _path: &Path) -> io::Result<()> {
            Err(io::ErrorKind::Unsupported.into())
        }

        fn git_entry(&self, dir: &Path) -> io::Result<bool> {
            self.git_calls.set(self.git_calls.get() + 1);
            self.answer(dir).git_entry.map_err(|fault| fault.error())
        }

        fn read_entries(&self, _dir: &Path, _limit: usize) -> io::Result<DirListing> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::{Fault, PathProbe, ScriptedProbe};
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn the_path_probe_answers_per_path_flips_them_and_counts_calls() {
        let probe = PathProbe::new();
        probe.set_present("/work/api", true);
        probe.set_missing("/work/web");
        probe.set_denied("/work/locked");

        assert!(probe.metadata_is_dir(Path::new("/work/api")).unwrap());
        assert!(probe.git_entry(Path::new("/work/api")).unwrap());
        let gone = probe.metadata_is_dir(Path::new("/work/web")).unwrap_err();
        assert_eq!(gone.kind(), io::ErrorKind::NotFound);
        let locked = probe
            .metadata_is_dir(Path::new("/work/locked"))
            .unwrap_err();
        assert_eq!(locked.kind(), io::ErrorKind::PermissionDenied);
        let locked = probe.git_entry(Path::new("/work/locked")).unwrap_err();
        assert_eq!(locked.to_string(), "Permission denied (os error 13)");
        let unset = probe.metadata_is_dir(Path::new("/work/unset")).unwrap_err();
        assert_eq!(unset.kind(), io::ErrorKind::NotFound);
        assert!(!probe.git_entry(Path::new("/work/unset")).unwrap());

        probe.set_present("/work/web", false);
        assert!(probe.metadata_is_dir(Path::new("/work/web")).unwrap());
        assert!(!probe.git_entry(Path::new("/work/web")).unwrap());

        assert_eq!(probe.metadata_calls.get(), 5);
        assert_eq!(probe.git_calls.get(), 4);
        assert_eq!(
            *probe.metadata_paths.borrow(),
            [
                PathBuf::from("/work/api"),
                PathBuf::from("/work/web"),
                PathBuf::from("/work/locked"),
                PathBuf::from("/work/unset"),
                PathBuf::from("/work/web"),
            ]
        );
        assert_eq!(
            probe.canonicalize(Path::new("/x")).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        assert_eq!(
            probe.list(Path::new("/x")).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
    }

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

    #[test]
    fn read_entries_reports_directories_and_follows_links() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("f"), "x").unwrap();
        fs::create_dir(tmp.path().join("d")).unwrap();
        symlink("d", tmp.path().join("l")).unwrap();
        symlink("nowhere", tmp.path().join("b")).unwrap();

        let listing = StdDirProbe.read_entries(tmp.path(), 100).unwrap();
        assert!(!listing.more);
        let mut seen: Vec<(String, bool)> = listing
            .entries
            .iter()
            .map(|entry| (entry.name.to_string_lossy().into_owned(), entry.is_dir))
            .collect();
        seen.sort();
        assert_eq!(
            seen,
            [
                ("b".to_string(), false),
                ("d".to_string(), true),
                ("f".to_string(), false),
                ("l".to_string(), true),
            ]
        );
    }

    #[test]
    fn read_entries_stops_at_the_limit_and_says_there_is_more() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["a", "b", "c", "d"] {
            fs::create_dir(tmp.path().join(name)).unwrap();
        }
        let listing = StdDirProbe.read_entries(tmp.path(), 2).unwrap();
        assert_eq!(listing.entries.len(), 2);
        assert!(listing.more);

        let listing = StdDirProbe.read_entries(tmp.path(), 4).unwrap();
        assert_eq!(listing.entries.len(), 4);
        assert!(!listing.more);
    }

    #[test]
    fn read_entries_of_a_missing_directory_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let err = StdDirProbe
            .read_entries(&tmp.path().join("gone"), 10)
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn the_scripted_probe_lists_what_it_was_given_and_records_the_directory() {
        let mut probe = ScriptedProbe::ok("/canonical");
        assert_eq!(
            probe.read_entries(Path::new("/a"), 5).unwrap(),
            DirListing::default()
        );
        probe.read_entries = Err(Fault::denied());
        let err = probe.read_entries(Path::new("/b"), 5).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(
            *probe.listed.borrow(),
            [PathBuf::from("/a"), PathBuf::from("/b")]
        );
        assert_eq!(
            PathProbe::new()
                .read_entries(Path::new("/x"), 1)
                .unwrap_err()
                .kind(),
            io::ErrorKind::Unsupported
        );
    }
}
