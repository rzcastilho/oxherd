//! Registered projects: names, paths, directory probing, and the project list.

pub mod name;
pub mod path;
pub mod probe;

use std::path::Path;

use self::name::default_name;
use self::probe::DirProbe;

/// Stable identifier of a project. Allocated from [`ProjectList::next_id`], never 0, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectId(pub u64);

/// A registered directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: ProjectId,
    /// Display name: trimmed, non-empty, no control characters, at most 255 scalar values.
    pub name: String,
    /// Canonical absolute path as the OS returned it at first registration, valid UTF-8.
    pub path: String,
    /// `path/.git` is a directory or a file.
    pub repository: bool,
    pub folded: bool,
}

/// What two paths are compared by: Unicode lower-casing of the canonical path (research P-07).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PathKey(String);

impl PathKey {
    pub fn of(path: &str) -> Self {
        Self(path.to_lowercase())
    }
}

/// A path that is already registered; `index` is the existing project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Duplicate {
    pub index: usize,
}

/// The registered projects in order of addition. Every operation returns a new list; none
/// mutates, so the caller applies a result only after it is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectList {
    pub projects: Vec<Project>,
    /// The id the next added project gets; greater than every id in `projects`.
    pub next_id: u64,
}

impl Default for ProjectList {
    fn default() -> Self {
        Self {
            projects: Vec::new(),
            next_id: 1,
        }
    }
}

impl ProjectList {
    /// Index of the project whose path key is `key`.
    pub fn find_by_key(&self, key: &PathKey) -> Option<usize> {
        self.projects
            .iter()
            .position(|project| PathKey::of(&project.path) == *key)
    }

    /// Index of the project with `id`.
    pub fn index_of(&self, id: ProjectId) -> Option<usize> {
        self.projects.iter().position(|project| project.id == id)
    }

    /// The list with a new, unfolded project at the end, named after the last path component.
    pub fn with_added(&self, path: &str, repository: bool) -> Result<Self, Duplicate> {
        if let Some(index) = self.find_by_key(&PathKey::of(path)) {
            return Err(Duplicate { index });
        }
        let mut next = self.clone();
        next.projects.push(Project {
            id: ProjectId(self.next_id),
            name: default_name(path),
            path: path.to_string(),
            repository,
            folded: false,
        });
        next.next_id += 1;
        Ok(next)
    }

    /// The list with the name of project `id` replaced; `name` is already validated.
    pub fn with_renamed(&self, id: ProjectId, name: &str) -> Self {
        self.with_project(id, |project| project.name = name.to_string())
    }

    /// The list with the fold state of project `id` negated.
    pub fn with_toggled_fold(&self, id: ProjectId) -> Self {
        self.with_project(id, |project| project.folded = !project.folded)
    }

    /// The list without project `id`; the others keep their order and `next_id` stays.
    pub fn without(&self, id: ProjectId) -> Self {
        let mut next = self.clone();
        next.projects.retain(|project| project.id != id);
        next
    }

    /// The list with each inspectable project's `repository` flag recomputed, and whether any
    /// flag changed. A project whose directory is missing or is not a directory, or whose probe
    /// fails, keeps the stored flag (research P-08, P-18).
    pub fn with_rechecked_flags(&self, probe: &dyn DirProbe) -> (Self, bool) {
        let mut next = self.clone();
        let mut changed = false;
        for project in &mut next.projects {
            let path = Path::new(&project.path);
            if !matches!(probe.metadata_is_dir(path), Ok(true)) {
                continue;
            }
            if let Ok(repository) = probe.git_entry(path)
                && repository != project.repository
            {
                project.repository = repository;
                changed = true;
            }
        }
        (next, changed)
    }

    fn with_project(&self, id: ProjectId, change: impl FnOnce(&mut Project)) -> Self {
        let mut next = self.clone();
        if let Some(project) = next.projects.iter_mut().find(|project| project.id == id) {
            change(project);
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list_of(paths: &[&str]) -> ProjectList {
        paths.iter().fold(ProjectList::default(), |list, path| {
            list.with_added(path, false).unwrap()
        })
    }

    #[test]
    fn a_default_list_is_empty_and_starts_at_id_1() {
        let list = ProjectList::default();
        assert!(list.projects.is_empty());
        assert_eq!(list.next_id, 1);
    }

    #[test]
    fn added_projects_are_appended_with_consecutive_ids() {
        let list = list_of(&["/tmp/x/api", "/tmp/x/web"]);
        let ids: Vec<_> = list.projects.iter().map(|p| p.id).collect();
        assert_eq!(ids, [ProjectId(1), ProjectId(2)]);
        assert_eq!(list.projects[0].path, "/tmp/x/api");
        assert_eq!(list.projects[1].path, "/tmp/x/web");
        assert_eq!(list.next_id, 3);
    }

    #[test]
    fn a_new_project_is_named_after_its_directory_and_unfolded() {
        let list = ProjectList::default()
            .with_added("/tmp/x/api", true)
            .unwrap();
        let project = &list.projects[0];
        assert_eq!(project.name, "api");
        assert!(project.repository);
        assert!(!project.folded);
    }

    #[test]
    fn a_path_differing_only_by_case_is_a_duplicate() {
        let list = list_of(&["/tmp/x/api", "/tmp/x/web"]);
        assert_eq!(
            list.with_added("/tmp/x/API", false),
            Err(Duplicate { index: 0 })
        );
        assert_eq!(
            list.with_added("/tmp/X/Web", false),
            Err(Duplicate { index: 1 })
        );
    }

    #[test]
    fn an_exactly_equal_path_is_a_duplicate() {
        let list = list_of(&["/tmp/x/api"]);
        assert_eq!(
            list.with_added("/tmp/x/api", true),
            Err(Duplicate { index: 0 })
        );
    }

    #[test]
    fn find_by_key_uses_the_lower_cased_path() {
        let list = list_of(&["/tmp/x/Api"]);
        assert_eq!(list.find_by_key(&PathKey::of("/TMP/X/API")), Some(0));
        assert_eq!(list.find_by_key(&PathKey::of("/tmp/x/other")), None);
    }

    #[test]
    fn removal_keeps_order_and_next_id_so_ids_are_never_reused() {
        let list = list_of(&["/a", "/b", "/c"]);
        let removed = list.without(ProjectId(2));
        let ids: Vec<_> = removed.projects.iter().map(|p| p.id).collect();
        assert_eq!(ids, [ProjectId(1), ProjectId(3)]);
        assert_eq!(removed.next_id, 4);

        let again = removed.with_added("/b", false).unwrap();
        assert_eq!(again.projects[2].id, ProjectId(4));
    }

    #[test]
    fn rename_and_fold_change_one_project() {
        let list = list_of(&["/a", "/b"]);
        let renamed = list.with_renamed(ProjectId(2), "docs");
        assert_eq!(renamed.projects[0].name, "a");
        assert_eq!(renamed.projects[1].name, "docs");

        let folded = list.with_toggled_fold(ProjectId(1));
        assert!(folded.projects[0].folded);
        assert!(!folded.projects[1].folded);
        assert!(!folded.with_toggled_fold(ProjectId(1)).projects[0].folded);
    }

    #[test]
    fn operations_leave_the_original_untouched() {
        let list = list_of(&["/a", "/b"]);
        let before = list.clone();
        let _ = list.with_added("/c", false);
        let _ = list.with_renamed(ProjectId(1), "x");
        let _ = list.with_toggled_fold(ProjectId(1));
        let _ = list.without(ProjectId(1));
        assert_eq!(list, before);
    }

    #[test]
    fn an_unknown_id_changes_nothing() {
        let list = list_of(&["/a"]);
        assert_eq!(list.with_renamed(ProjectId(9), "x"), list);
        assert_eq!(list.with_toggled_fold(ProjectId(9)), list);
        assert_eq!(list.without(ProjectId(9)), list);
    }

    #[test]
    fn index_of_finds_by_id() {
        let list = list_of(&["/a", "/b"]).without(ProjectId(1));
        assert_eq!(list.index_of(ProjectId(2)), Some(0));
        assert_eq!(list.index_of(ProjectId(1)), None);
    }

    // ---- the launch re-check ----

    use super::probe::StdDirProbe;
    use super::probe::fake::{Fault, ScriptedProbe};
    use std::fs;

    /// A list of `(path, repository)` entries, in order.
    fn flagged(entries: &[(&str, bool)]) -> ProjectList {
        entries
            .iter()
            .fold(ProjectList::default(), |list, (path, flag)| {
                list.with_added(path, *flag).unwrap()
            })
    }

    #[test]
    fn a_recheck_that_finds_the_same_flags_changes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let plain = tmp.path().join("plain");
        let repo = tmp.path().join("repo");
        fs::create_dir_all(&plain).unwrap();
        fs::create_dir_all(repo.join(".git")).unwrap();
        let list = flagged(&[
            (plain.to_str().unwrap(), false),
            (repo.to_str().unwrap(), true),
        ]);

        let (rechecked, changed) = list.with_rechecked_flags(&StdDirProbe);

        assert!(!changed);
        assert_eq!(rechecked, list);
    }

    #[test]
    fn a_flag_is_recomputed_in_both_directions() {
        let tmp = tempfile::tempdir().unwrap();
        let became_repo = tmp.path().join("became-repo");
        let lost_git = tmp.path().join("lost-git");
        let untouched = tmp.path().join("untouched");
        fs::create_dir_all(became_repo.join(".git")).unwrap();
        fs::create_dir_all(&lost_git).unwrap();
        fs::create_dir_all(&untouched).unwrap();
        let list = flagged(&[
            (became_repo.to_str().unwrap(), false),
            (lost_git.to_str().unwrap(), true),
            (untouched.to_str().unwrap(), false),
        ]);

        let (rechecked, changed) = list.with_rechecked_flags(&StdDirProbe);

        assert!(changed);
        let flags: Vec<_> = rechecked.projects.iter().map(|p| p.repository).collect();
        assert_eq!(flags, [true, false, false]);
        // Only flags change.
        assert_eq!(rechecked.next_id, list.next_id);
        let names: Vec<_> = rechecked.projects.iter().map(|p| &p.name).collect();
        let before: Vec<_> = list.projects.iter().map(|p| &p.name).collect();
        assert_eq!(names, before);
    }

    #[test]
    fn a_missing_directory_or_a_file_keeps_its_flag() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("file");
        fs::write(&file, "x").unwrap();
        let gone = tmp.path().join("gone");
        let list = flagged(&[
            (gone.to_str().unwrap(), true),
            (file.to_str().unwrap(), true),
        ]);

        let (rechecked, changed) = list.with_rechecked_flags(&StdDirProbe);

        assert!(!changed);
        assert_eq!(rechecked, list);
    }

    #[test]
    fn a_probe_error_keeps_the_stored_flag() {
        let list = flagged(&[("/a", true), ("/b", false)]);
        let mut probe = ScriptedProbe::ok("/unused");
        probe.git_entry = Err(Fault::denied());

        let (rechecked, changed) = list.with_rechecked_flags(&probe);
        assert!(!changed);
        assert_eq!(rechecked, list);

        probe.metadata_is_dir = Err(Fault::denied());
        probe.git_entry = Ok(false);
        let (rechecked, changed) = list.with_rechecked_flags(&probe);
        assert!(!changed);
        assert_eq!(rechecked, list);
    }

    #[test]
    fn the_recheck_leaves_the_original_list_untouched() {
        let list = flagged(&[("/a", true)]);
        let before = list.clone();
        let mut probe = ScriptedProbe::ok("/unused");
        probe.git_entry = Ok(false);

        let (rechecked, changed) = list.with_rechecked_flags(&probe);

        assert!(changed);
        assert!(!rechecked.projects[0].repository);
        assert_eq!(list, before);
    }
}
