//! Whether a project's directory is still there: one rule, one pass (research R-01, R-03).

use std::collections::BTreeSet;
use std::io;
use std::path::Path;

use super::probe::DirProbe;
use super::{ProjectId, ProjectList};

/// What one read-only probe of a project directory found.
#[derive(Debug)]
pub enum DirState {
    /// A directory is there.
    Present,
    /// Nothing is there, or a file is: removed, renamed, a missing parent, a dangling link.
    Missing,
    /// The probe could not tell, e.g. `PermissionDenied`. The error is kept so the paths that show
    /// it verbatim can.
    Inconclusive(io::Error),
}

/// Classifies the answer of `probe.metadata_is_dir(path)`. Never writes.
pub fn dir_state(probe: &dyn DirProbe, path: &Path) -> DirState {
    match probe.metadata_is_dir(path) {
        Ok(true) => DirState::Present,
        Ok(false) => DirState::Missing,
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            DirState::Missing
        }
        Err(err) => DirState::Inconclusive(err),
    }
}

/// The result of one availability pass over the project list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectCheck {
    /// The input list with each present project's `repository` flag recomputed. A missing or
    /// inconclusive project, or one whose `.git` check failed, keeps its flag.
    pub projects: ProjectList,
    /// Whether any `repository` flag differs from the input.
    pub flags_changed: bool,
    /// The listed projects whose directory is missing.
    pub missing: BTreeSet<ProjectId>,
}

impl ProjectList {
    /// One pass: per project, in list order, one `dir_state` and, for a present project only, one
    /// `git_entry`. A present project leaves `missing`, a missing one joins it, and an
    /// inconclusive one stays as `missing` had it.
    pub fn checked(&self, probe: &dyn DirProbe, missing: &BTreeSet<ProjectId>) -> ProjectCheck {
        let mut projects = self.clone();
        let mut flags_changed = false;
        let mut now_missing = BTreeSet::new();
        for project in &mut projects.projects {
            let path = Path::new(&project.path);
            match dir_state(probe, path) {
                DirState::Present => {
                    if let Ok(repository) = probe.git_entry(path)
                        && repository != project.repository
                    {
                        project.repository = repository;
                        flags_changed = true;
                    }
                }
                DirState::Missing => {
                    now_missing.insert(project.id);
                }
                DirState::Inconclusive(_) => {
                    if missing.contains(&project.id) {
                        now_missing.insert(project.id);
                    }
                }
            }
        }
        ProjectCheck {
            projects,
            flags_changed,
            missing: now_missing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::probe::StdDirProbe;
    use crate::projects::probe::fake::{Fault, PathProbe};
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    fn list(paths: &[(&str, bool)]) -> ProjectList {
        let mut list = ProjectList::default();
        for (path, repository) in paths {
            list = list.with_added(path, *repository).unwrap();
        }
        list
    }

    fn ids(list: &ProjectList) -> Vec<ProjectId> {
        list.projects.iter().map(|project| project.id).collect()
    }

    #[test]
    fn dir_state_classifies_each_probe_answer() {
        let probe = PathProbe::new();
        probe.set_present("/present", true);
        probe.set("/file", Ok(false), Ok(false));
        probe.set_missing("/gone");
        probe.set(
            "/parent-is-file",
            Err(Fault::new(
                io::ErrorKind::NotADirectory,
                "Not a directory (os error 20)",
            )),
            Ok(false),
        );
        probe.set_denied("/locked");

        assert!(matches!(
            dir_state(&probe, Path::new("/present")),
            DirState::Present
        ));
        assert!(matches!(
            dir_state(&probe, Path::new("/file")),
            DirState::Missing
        ));
        assert!(matches!(
            dir_state(&probe, Path::new("/gone")),
            DirState::Missing
        ));
        assert!(matches!(
            dir_state(&probe, Path::new("/parent-is-file")),
            DirState::Missing
        ));
        let locked = dir_state(&probe, Path::new("/locked"));
        assert!(matches!(
            &locked,
            DirState::Inconclusive(err)
                if err.kind() == io::ErrorKind::PermissionDenied
                    && err.to_string() == "Permission denied (os error 13)"
        ));
    }

    #[test]
    fn a_removed_a_file_and_a_dangling_link_are_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let removed = tmp.path().join("removed");
        fs::create_dir(&removed).unwrap();
        assert!(matches!(
            dir_state(&StdDirProbe, &removed),
            DirState::Present
        ));
        fs::remove_dir(&removed).unwrap();
        let file = tmp.path().join("file");
        fs::write(&file, "x").unwrap();
        let dangling = tmp.path().join("dangling");
        symlink("nowhere", &dangling).unwrap();

        assert!(matches!(
            dir_state(&StdDirProbe, &removed),
            DirState::Missing
        ));
        assert!(matches!(dir_state(&StdDirProbe, &file), DirState::Missing));
        assert!(matches!(
            dir_state(&StdDirProbe, &dangling),
            DirState::Missing
        ));
        assert!(matches!(
            dir_state(&StdDirProbe, &file.join("below")),
            DirState::Missing
        ));
    }

    #[test]
    fn a_pass_probes_each_project_once_in_order() {
        let probe = PathProbe::new();
        probe.set_present("/a", true);
        probe.set_missing("/b");
        probe.set_present("/c", false);
        let projects = list(&[("/a", true), ("/b", true), ("/c", false)]);

        let check = projects.checked(&probe, &BTreeSet::new());

        assert_eq!(probe.metadata_calls.get(), 3);
        assert_eq!(probe.git_calls.get(), 2);
        assert_eq!(
            *probe.metadata_paths.borrow(),
            [
                PathBuf::from("/a"),
                PathBuf::from("/b"),
                PathBuf::from("/c")
            ]
        );
        assert_eq!(check.missing, BTreeSet::from([ProjectId(2)]));
        assert!(!check.flags_changed);
        assert_eq!(check.projects, projects);
    }

    #[test]
    fn an_inconclusive_probe_keeps_mark_and_flag() {
        let probe = PathProbe::new();
        probe.set_denied("/marked");
        probe.set_denied("/unmarked");
        let projects = list(&[("/marked", true), ("/unmarked", true)]);
        let marked = BTreeSet::from([ProjectId(1)]);

        let check = projects.checked(&probe, &marked);

        assert_eq!(check.missing, marked);
        assert!(!check.flags_changed);
        assert_eq!(check.projects, projects);
        assert_eq!(probe.git_calls.get(), 0);
    }

    #[test]
    fn a_directory_without_git_updates_the_flag_and_stays_available() {
        let probe = PathProbe::new();
        probe.set_present("/api", false);
        let projects = list(&[("/api", true)]);

        let check = projects.checked(&probe, &BTreeSet::new());

        assert!(check.flags_changed);
        assert!(!check.projects.projects[0].repository);
        assert!(check.missing.is_empty());
        // Only the flag changes.
        assert_eq!(ids(&check.projects), ids(&projects));
        assert_eq!(check.projects.projects[0].name, projects.projects[0].name);
        assert_eq!(check.projects.next_id, projects.next_id);
    }

    #[test]
    fn a_present_project_leaves_the_missing_set() {
        let probe = PathProbe::new();
        probe.set_present("/api", true);
        probe.set_missing("/web");
        let projects = list(&[("/api", false), ("/web", true)]);
        // `/gone` is no longer listed: its id drops out too.
        let marked = BTreeSet::from([ProjectId(1), ProjectId(2), ProjectId(9)]);

        let check = projects.checked(&probe, &marked);

        assert_eq!(check.missing, BTreeSet::from([ProjectId(2)]));
        // The flag follows the `.git` answer.
        assert!(check.flags_changed);
        assert!(check.projects.projects[0].repository);
        // A missing project keeps its flag.
        assert!(check.projects.projects[1].repository);
    }
}
