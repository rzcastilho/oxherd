//! The file-system boundary of the workspace gateway (research W-14). This file is the only
//! deletion site outside `src/store/`.

use std::ffi::OsString;
use std::fmt::Debug;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// What a path holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Absent,
    Folder,
    /// A file, a dangling link, or anything else that is not a folder.
    Other,
}

/// The only way the gateway reads or changes the file system.
pub trait WorkspaceFs: Debug {
    /// What `path` is; a link to a folder is a folder.
    fn entry_kind(&self, path: &Path) -> io::Result<EntryKind>;

    /// The names of the entries of folder `dir`, in byte order.
    fn entries(&self, dir: &Path) -> io::Result<Vec<String>>;

    /// Creates `path`, one level only; fails when it is present.
    fn create_dir(&self, path: &Path) -> io::Result<()>;

    /// `path` with its longest existing ancestor resolved (symlinks, `/var` → `/private/var`) and
    /// the missing components appended unchanged (research W-05). Read-only; a path with no
    /// existing ancestor is returned as written.
    fn canonical_location(&self, path: &Path) -> PathBuf;

    /// Removes folder `path`; fails when it is not empty.
    fn remove_empty_dir(&self, path: &Path) -> io::Result<()>;

    /// Removes `path` and everything in it. Only rollback calls it, for a folder the ledger proves
    /// did not exist before the attempt.
    fn remove_created_tree(&self, path: &Path) -> io::Result<()>;
}

/// Whether `left` and `right` are the same directory, decided by device and inode, not by their
/// spelling: a symlinked parent or a case-insensitive volume cannot cause a false mismatch
/// (research W-04). A path that cannot be read is not the same as any other.
pub fn same_directory(left: &Path, right: &Path) -> bool {
    match (fs::metadata(left), fs::metadata(right)) {
        (Ok(left), Ok(right)) => left.dev() == right.dev() && left.ino() == right.ino(),
        _ => false,
    }
}

/// [`WorkspaceFs`] over `std::fs`.
#[derive(Debug, Clone, Copy, Default)]
pub struct StdWorkspaceFs;

impl WorkspaceFs for StdWorkspaceFs {
    fn entry_kind(&self, path: &Path) -> io::Result<EntryKind> {
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(EntryKind::Absent),
            Err(error) => Err(error),
            Ok(_) => match fs::metadata(path) {
                Ok(metadata) if metadata.is_dir() => Ok(EntryKind::Folder),
                Ok(_) => Ok(EntryKind::Other),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(EntryKind::Other),
                Err(error) => Err(error),
            },
        }
    }

    fn entries(&self, dir: &Path) -> io::Result<Vec<String>> {
        let mut names = fs::read_dir(dir)?
            .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
            .collect::<io::Result<Vec<_>>>()?;
        names.sort();
        Ok(names)
    }

    fn create_dir(&self, path: &Path) -> io::Result<()> {
        fs::create_dir(path)
    }

    fn canonical_location(&self, path: &Path) -> PathBuf {
        let mut existing = path.to_path_buf();
        let mut missing: Vec<OsString> = Vec::new();
        loop {
            if let Ok(real) = fs::canonicalize(&existing) {
                return missing
                    .iter()
                    .rev()
                    .fold(real, |real, part| real.join(part));
            }
            match existing.file_name() {
                Some(last) => {
                    missing.push(last.to_owned());
                    existing.pop();
                }
                None => return path.to_path_buf(),
            }
        }
    }

    fn remove_empty_dir(&self, path: &Path) -> io::Result<()> {
        fs::remove_dir(path)
    }

    fn remove_created_tree(&self, path: &Path) -> io::Result<()> {
        fs::remove_dir_all(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn entry_kind_tells_absent_folder_and_other() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("dir")).unwrap();
        fs::write(tmp.path().join("file"), "x").unwrap();
        symlink(tmp.path().join("dir"), tmp.path().join("link")).unwrap();
        symlink(tmp.path().join("gone"), tmp.path().join("dangling")).unwrap();
        let kind = |name: &str| StdWorkspaceFs.entry_kind(&tmp.path().join(name)).unwrap();
        assert_eq!(kind("missing"), EntryKind::Absent);
        assert_eq!(kind("dir"), EntryKind::Folder);
        assert_eq!(kind("file"), EntryKind::Other);
        assert_eq!(kind("link"), EntryKind::Folder);
        assert_eq!(kind("dangling"), EntryKind::Other);
    }

    #[test]
    fn entries_lists_names_in_byte_order() {
        let tmp = tempfile::tempdir().unwrap();
        // No two names differ only by letter case, so the test holds on a case-insensitive
        // volume (macOS) too: byte order puts the upper-case `C` first.
        for name in ["b", "C", "a"] {
            fs::write(tmp.path().join(name), "").unwrap();
        }
        assert_eq!(StdWorkspaceFs.entries(tmp.path()).unwrap(), ["C", "a", "b"]);
        assert!(StdWorkspaceFs.entries(&tmp.path().join("nope")).is_err());
    }

    #[test]
    fn create_dir_makes_one_level_and_refuses_an_existing_path() {
        let tmp = tempfile::tempdir().unwrap();
        let made = tmp.path().join("root");
        StdWorkspaceFs.create_dir(&made).unwrap();
        assert!(made.is_dir());
        let again = StdWorkspaceFs.create_dir(&made).unwrap_err();
        assert_eq!(again.kind(), io::ErrorKind::AlreadyExists);
        let deep = StdWorkspaceFs.create_dir(&tmp.path().join("a").join("b"));
        assert_eq!(deep.unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn remove_empty_dir_refuses_a_folder_with_content() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("root");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("x"), "").unwrap();
        assert!(StdWorkspaceFs.remove_empty_dir(&folder).is_err());
        assert!(folder.join("x").exists());
        fs::remove_file(folder.join("x")).unwrap();
        StdWorkspaceFs.remove_empty_dir(&folder).unwrap();
        assert!(!folder.exists());
    }

    #[test]
    fn remove_created_tree_removes_the_folder_and_its_content() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("target");
        fs::create_dir_all(folder.join("sub")).unwrap();
        fs::write(folder.join("sub").join("x"), "").unwrap();
        StdWorkspaceFs.remove_created_tree(&folder).unwrap();
        assert!(!folder.exists());
        assert!(tmp.path().exists());
    }

    #[test]
    fn canonical_location_of_an_existing_path_is_its_real_path() {
        let tmp = tempfile::tempdir().unwrap();
        let real = fs::canonicalize(tmp.path()).unwrap();
        fs::create_dir(real.join("dir")).unwrap();
        symlink(real.join("dir"), real.join("link")).unwrap();
        assert_eq!(
            StdWorkspaceFs.canonical_location(&real.join("link")),
            real.join("dir")
        );
    }

    #[test]
    fn canonical_location_of_a_missing_path_under_a_symlinked_parent_joins_the_real_parent() {
        let tmp = tempfile::tempdir().unwrap();
        let real = fs::canonicalize(tmp.path()).unwrap();
        fs::create_dir(real.join("parent")).unwrap();
        symlink(real.join("parent"), real.join("alias")).unwrap();
        assert_eq!(
            StdWorkspaceFs.canonical_location(&real.join("alias").join("api-oxherd").join("fix")),
            real.join("parent").join("api-oxherd").join("fix")
        );
    }

    #[test]
    fn the_same_directory_is_decided_by_identity_not_by_spelling() {
        let tmp = tempfile::tempdir().unwrap();
        let real = fs::canonicalize(tmp.path()).unwrap();
        fs::create_dir(real.join("dir")).unwrap();
        fs::create_dir(real.join("other")).unwrap();
        symlink(real.join("dir"), real.join("link")).unwrap();
        assert!(same_directory(&real.join("dir"), &real.join("link")));
        assert!(same_directory(
            &real.join("dir"),
            &real.join("dir").join("..").join("dir")
        ));
        assert!(!same_directory(&real.join("dir"), &real.join("other")));
        assert!(!same_directory(&real.join("dir"), &real.join("missing")));
        assert!(!same_directory(
            &real.join("missing"),
            &real.join("missing")
        ));
    }

    #[test]
    fn canonical_location_with_no_existing_ancestor_is_returned_as_written() {
        let path = Path::new("oxherd-no-such-folder/a/b");
        assert_eq!(StdWorkspaceFs.canonical_location(path), path);
    }
}
