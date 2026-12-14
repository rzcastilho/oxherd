//! Executable lookup on PATH.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use rustix::fs::Access;

/// The first `name` on `path` that is a regular file the current user can execute.
///
/// Empty and relative entries are skipped, symlinks are followed, and nothing is run.
pub fn find_executable(name: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    std::env::split_paths(path?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable_file(candidate))
}

fn is_executable_file(candidate: &Path) -> bool {
    fs::metadata(candidate).is_ok_and(|metadata| metadata.is_file())
        && rustix::fs::access(candidate, Access::EXEC_OK).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn file(path: &Path, mode: u32) {
        fs::write(path, "#!/bin/sh\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn join(dirs: &[&Path]) -> OsString {
        std::env::join_paths(dirs).unwrap()
    }

    #[test]
    fn finds_an_executable_file() {
        let tmp = tempfile::tempdir().unwrap();
        file(&tmp.path().join("tool"), 0o755);
        let found = find_executable("tool", Some(&join(&[tmp.path()])));
        assert_eq!(found, Some(tmp.path().join("tool")));
    }

    #[test]
    fn a_file_without_execute_permission_is_not_found() {
        let tmp = tempfile::tempdir().unwrap();
        file(&tmp.path().join("tool"), 0o644);
        assert_eq!(find_executable("tool", Some(&join(&[tmp.path()]))), None);
    }

    #[test]
    fn a_directory_with_the_name_is_not_found() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("tool")).unwrap();
        assert_eq!(find_executable("tool", Some(&join(&[tmp.path()]))), None);
    }

    #[test]
    fn a_symlink_to_an_executable_is_found() {
        let tmp = tempfile::tempdir().unwrap();
        file(&tmp.path().join("real"), 0o755);
        symlink(tmp.path().join("real"), tmp.path().join("tool")).unwrap();
        let found = find_executable("tool", Some(&join(&[tmp.path()])));
        assert_eq!(found, Some(tmp.path().join("tool")));
    }

    #[test]
    fn a_dangling_symlink_is_not_found() {
        let tmp = tempfile::tempdir().unwrap();
        symlink(tmp.path().join("missing"), tmp.path().join("tool")).unwrap();
        assert_eq!(find_executable("tool", Some(&join(&[tmp.path()]))), None);
    }

    /// `absolute`, spelled relative to the working directory.
    fn relative_to_cwd(absolute: &Path) -> PathBuf {
        let depth = std::env::current_dir().unwrap().components().count() - 1;
        PathBuf::from("../".repeat(depth)).join(absolute.strip_prefix("/").unwrap())
    }

    #[test]
    fn a_relative_entry_is_skipped() {
        let tmp = tempfile::tempdir().unwrap();
        file(&tmp.path().join("tool"), 0o755);
        let relative = relative_to_cwd(tmp.path());
        assert!(relative.join("tool").is_file());
        assert_eq!(find_executable("tool", Some(relative.as_os_str())), None);
    }

    #[test]
    fn an_empty_entry_is_skipped() {
        // An empty entry would mean the working directory: this name reaches an executable
        // from there (the test binary), so accepting the entry would find it.
        let exe = relative_to_cwd(&std::env::current_exe().unwrap());
        let name = exe.to_str().unwrap();
        assert!(is_executable_file(&exe));
        assert_eq!(find_executable(name, Some(OsStr::new(""))), None);
        assert_eq!(find_executable(name, Some(OsStr::new(":"))), None);
    }

    #[test]
    fn an_unset_path_finds_nothing() {
        assert_eq!(find_executable("sh", None), None);
    }

    #[test]
    fn the_first_accepted_entry_wins() {
        let tmp = tempfile::tempdir().unwrap();
        let (skipped, first, second) = (
            tmp.path().join("skipped"),
            tmp.path().join("first"),
            tmp.path().join("second"),
        );
        for dir in [&skipped, &first, &second] {
            fs::create_dir(dir).unwrap();
        }
        file(&skipped.join("tool"), 0o644);
        file(&first.join("tool"), 0o755);
        file(&second.join("tool"), 0o755);
        let found = find_executable("tool", Some(&join(&[&skipped, &first, &second])));
        assert_eq!(found, Some(first.join("tool")));
    }
}
