//! The collision pre-check of creation (research W-06): a pure function over listings the gateway
//! gathered, comparing names after Unicode lower-casing so the result does not depend on the
//! file system.

use std::path::{Path, PathBuf};

use super::BRANCH_PREFIX;
use super::fs::EntryKind;
use super::parse::Branch;

/// A registered worktree, by the path git listed and by its canonical location (research W-05).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registered {
    pub listed: PathBuf,
    pub canonical: PathBuf,
}

/// Whether two canonical locations are the same path after Unicode lower-casing (research W-05).
pub fn canonical_matches(left: &Path, right: &Path) -> bool {
    left.to_string_lossy().to_lowercase() == right.to_string_lossy().to_lowercase()
}

/// The first collision of a new workspace named `name` on `branch`, as the `<what failed>` clause
/// of FR-009, or `None`. `target` is `<project folder>/<name>`; it and the `canonical` paths of
/// `worktrees` arrive already through `canonical_location`. `root_state` is the state of the
/// project folder, `parent_entries` the names in the worktrees root (empty while it is absent),
/// and `entries` those in the project folder (empty while it is absent). The checks run in the
/// order of contracts/workspace-naming.md §3. The eight inputs are the listings the gateway
/// gathered; a struct would only rename them.
#[allow(clippy::too_many_arguments)]
pub fn find_collision(
    name: &str,
    branch: &str,
    branches: &[Branch],
    worktrees: &[Registered],
    root_state: EntryKind,
    parent_entries: &[String],
    entries: &[String],
    target: &Path,
) -> Option<String> {
    let root = target.parent()?;
    let parent = root.parent()?;
    let root_name = root.file_name()?.to_string_lossy();
    let branch = branch.to_lowercase();
    let branch_children = format!("{branch}/");

    // 1, 2: branches.
    let taken = |predicate: &dyn Fn(&str) -> bool| {
        branches
            .iter()
            .map(|branch| branch.name.as_str())
            .find(|existing| predicate(&existing.to_lowercase()))
    };
    let prefix = BRANCH_PREFIX.trim_end_matches('/');
    if let Some(existing) = taken(&|lower| lower == prefix) {
        return Some(format!("branch {existing} already exists"));
    }
    if let Some(existing) = taken(&|lower| lower == branch || lower.starts_with(&branch_children)) {
        return Some(format!("branch {existing} already exists"));
    }

    // 3: the project folder is something else.
    if root_state == EntryKind::Other {
        return Some(format!("folder {} already exists", root.display()));
    }

    // 4: an entry of the worktrees root that only letter case tells from the project folder.
    let wanted = root_name.to_lowercase();
    let mut siblings: Vec<&str> = parent_entries
        .iter()
        .map(String::as_str)
        .filter(|entry| entry.to_lowercase() == wanted)
        .collect();
    siblings.sort_unstable();
    let shared = match root_state {
        EntryKind::Folder if siblings.contains(&root_name.as_ref()) => Some(root_name.as_ref()),
        // A case-insensitive volume lists the stored spelling: the only match is the folder.
        EntryKind::Folder if siblings.len() == 1 => siblings.first().copied(),
        _ => None,
    };
    if let Some(sibling) = siblings.iter().find(|sibling| Some(**sibling) != shared) {
        return Some(format!(
            "folder {} already exists",
            parent.join(sibling).display()
        ));
    }

    // 5: an entry of the project folder.
    let wanted = name.to_lowercase();
    if let Some(entry) = entries.iter().find(|entry| entry.to_lowercase() == wanted) {
        return Some(format!(
            "folder {} already exists",
            root.join(entry).display()
        ));
    }

    // 6: a worktree registered at the target, whether or not its folder is still there.
    worktrees
        .iter()
        .find(|record| canonical_matches(&record.canonical, target))
        .map(|record| {
            format!(
                "git already has a worktree registered at {}",
                record.listed.display()
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::ObjectId;

    const OID: &str = "55100d24a492c8a038d7c2018ce0d40b09876d31";

    fn branch(name: &str) -> Branch {
        Branch {
            tip: ObjectId::parse(OID).unwrap(),
            name: name.to_string(),
        }
    }

    fn registered(path: &str, canonical: &str) -> Registered {
        Registered {
            listed: PathBuf::from(path),
            canonical: PathBuf::from(canonical),
        }
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    const TARGET: &str = "/w/api-70467eff/fix-login";
    const BRANCH: &str = "oxherd/fix-login-70467eff";

    /// The check of project `api` in `/w` with the given state.
    fn check(
        branches: &[&str],
        worktrees: &[Registered],
        root: EntryKind,
        parent: &[&str],
        entries: &[&str],
    ) -> Option<String> {
        let branches: Vec<Branch> = branches.iter().map(|name| branch(name)).collect();
        find_collision(
            "fix-login",
            BRANCH,
            &branches,
            worktrees,
            root,
            &names(parent),
            &names(entries),
            Path::new(TARGET),
        )
    }

    fn free() -> Option<String> {
        check(&["main"], &[], EntryKind::Absent, &["api"], &[])
    }

    #[test]
    fn nothing_collides_in_a_fresh_repository() {
        assert_eq!(free(), None);
    }

    #[test]
    fn rule_1_a_branch_named_oxherd_in_any_letter_case() {
        for existing in ["oxherd", "Oxherd", "OXHERD"] {
            assert_eq!(
                check(&[existing], &[], EntryKind::Absent, &[], &[]),
                Some(format!("branch {existing} already exists"))
            );
        }
    }

    #[test]
    fn rule_2_the_same_branch_in_another_letter_case_reports_the_spelling_found() {
        assert_eq!(
            check(
                &["main", "oxherd/Fix-Login-70467EFF"],
                &[],
                EntryKind::Absent,
                &[],
                &[]
            ),
            Some("branch oxherd/Fix-Login-70467EFF already exists".to_string())
        );
        assert_eq!(
            check(
                &["oxherd/fix-login-70467eff"],
                &[],
                EntryKind::Absent,
                &[],
                &[]
            ),
            Some("branch oxherd/fix-login-70467eff already exists".to_string())
        );
    }

    #[test]
    fn rule_2_a_branch_below_the_name_collides() {
        assert_eq!(
            check(
                &["oxherd/fix-login-70467eff/x"],
                &[],
                EntryKind::Absent,
                &[],
                &[]
            ),
            Some("branch oxherd/fix-login-70467eff/x already exists".to_string())
        );
    }

    #[test]
    fn branches_that_only_share_a_prefix_do_not_collide() {
        assert_eq!(
            check(
                &[
                    "oxherd-other",
                    "oxherd/fix-login-70467eff-2",
                    "oxherd/other"
                ],
                &[],
                EntryKind::Absent,
                &[],
                &[]
            ),
            None
        );
    }

    #[test]
    fn rule_3_a_shared_folder_that_is_not_a_folder() {
        assert_eq!(
            check(&[], &[], EntryKind::Other, &["api-70467eff"], &[]),
            Some("folder /w/api-70467eff already exists".to_string())
        );
    }

    #[test]
    fn rule_4_without_a_shared_folder_a_case_variant_in_the_parent_collides() {
        assert_eq!(
            check(&[], &[], EntryKind::Absent, &["API-70467eff", "api"], &[]),
            Some("folder /w/API-70467eff already exists".to_string())
        );
    }

    #[test]
    fn rule_4_with_the_shared_folder_a_second_spelling_collides() {
        assert_eq!(
            check(
                &[],
                &[],
                EntryKind::Folder,
                &["API-70467eff", "api-70467eff"],
                &[]
            ),
            Some("folder /w/API-70467eff already exists".to_string())
        );
    }

    #[test]
    fn rule_4_a_single_stored_spelling_is_the_shared_folder_itself() {
        assert_eq!(
            check(&[], &[], EntryKind::Folder, &["API-70467eff"], &[]),
            None
        );
        assert_eq!(
            check(&[], &[], EntryKind::Folder, &["api-70467eff"], &[]),
            None
        );
    }

    #[test]
    fn rule_4_two_variants_none_spelled_like_the_folder_collide() {
        assert_eq!(
            check(
                &[],
                &[],
                EntryKind::Folder,
                &["API-70467EFF", "API-70467eff"],
                &[]
            ),
            Some("folder /w/API-70467EFF already exists".to_string())
        );
    }

    #[test]
    fn rule_4_an_entry_that_only_starts_like_the_folder_is_no_collision() {
        assert_eq!(
            check(&[], &[], EntryKind::Absent, &["api-70467eff-old"], &[]),
            None
        );
    }

    #[test]
    fn rule_5_an_entry_of_the_shared_folder_with_the_name() {
        assert_eq!(
            check(
                &[],
                &[],
                EntryKind::Folder,
                &["api-70467eff"],
                &["Fix-Login", "other"]
            ),
            Some("folder /w/api-70467eff/Fix-Login already exists".to_string())
        );
        assert_eq!(
            check(&[], &[], EntryKind::Folder, &["api-70467eff"], &["other"]),
            None
        );
    }

    #[test]
    fn rule_6_a_registered_worktree_at_the_target_even_when_its_folder_is_gone() {
        let record = registered(TARGET, TARGET);
        assert_eq!(
            check(&[], &[record], EntryKind::Folder, &["api-70467eff"], &[]),
            Some(format!("git already has a worktree registered at {TARGET}"))
        );
    }

    #[test]
    fn rule_6_matches_the_canonical_location_after_lower_casing_and_names_the_listed_path() {
        let record = registered(
            "/private/w/API-70467eff/Fix-Login",
            "/W/api-70467eff/FIX-LOGIN",
        );
        assert_eq!(
            check(&[], &[record], EntryKind::Folder, &["api-70467eff"], &[]),
            Some(
                "git already has a worktree registered at /private/w/API-70467eff/Fix-Login"
                    .to_string()
            )
        );
        let other = registered("/w/api-70467eff/other", "/w/api-70467eff/other");
        assert_eq!(
            check(&[], &[other], EntryKind::Folder, &["api-70467eff"], &[]),
            None
        );
    }

    #[test]
    fn the_rules_report_in_the_order_of_w_06() {
        let record = registered(TARGET, TARGET);
        // Rules 1 and 6 both hold: the branch comes first.
        assert_eq!(
            check(
                &["oxherd"],
                std::slice::from_ref(&record),
                EntryKind::Folder,
                &["api-70467eff"],
                &["fix-login"]
            ),
            Some("branch oxherd already exists".to_string())
        );
        // Rules 5 and 6 both hold: the folder entry comes first.
        assert_eq!(
            check(
                &[],
                &[record],
                EntryKind::Folder,
                &["api-70467eff"],
                &["fix-login"]
            ),
            Some("folder /w/api-70467eff/fix-login already exists".to_string())
        );
    }

    #[test]
    fn unicode_names_compare_after_lower_casing() {
        let branches = [branch("oxherd/ÄRGER-70467EFF")];
        let found = find_collision(
            "ärger",
            "oxherd/ärger-70467eff",
            &branches,
            &[],
            EntryKind::Absent,
            &[],
            &[],
            Path::new("/w/api-70467eff/ärger"),
        );
        assert_eq!(
            found,
            Some("branch oxherd/ÄRGER-70467EFF already exists".to_string())
        );
    }

    #[test]
    fn a_legacy_branch_does_not_block_the_hashed_branch() {
        assert_eq!(
            check(
                &["main", "oxherd/fix-login", "oxherd/Fix-Login"],
                &[],
                EntryKind::Absent,
                &[],
                &[]
            ),
            None
        );
    }

    #[test]
    fn a_user_branch_equal_to_the_hashed_name_is_refused() {
        assert_eq!(
            check(
                &["oxherd/fix-login-70467eff"],
                &[],
                EntryKind::Absent,
                &[],
                &[]
            ),
            Some("branch oxherd/fix-login-70467eff already exists".to_string())
        );
    }

    #[test]
    fn the_branch_comes_from_the_caller_not_from_the_name() {
        // The same name with another hash is another branch.
        let branches = [branch("oxherd/fix-login-aaaaaaaa")];
        assert_eq!(
            find_collision(
                "fix-login",
                BRANCH,
                &branches,
                &[],
                EntryKind::Absent,
                &[],
                &[],
                Path::new(TARGET),
            ),
            None
        );
    }
}
