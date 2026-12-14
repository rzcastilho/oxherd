//! Parsers for git's machine-readable output (research W-05, W-08, W-09). A malformed input is an
//! error naming what is wrong, never a panic.

use std::collections::BTreeSet;
use std::path::PathBuf;

use super::ObjectId;

const HEADS: &str = "refs/heads/";

/// One record of `worktree list --porcelain -z`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeRecord {
    /// The path as git listed it.
    pub path: PathBuf,
    /// The full name of the checked-out branch (`refs/heads/<short>`); `None` when detached or
    /// bare.
    pub branch: Option<String>,
}

/// One local branch of `for-each-ref`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub tip: ObjectId,
    /// The name without `refs/heads/`.
    pub name: String,
}

/// The number of changed paths in `status --porcelain=v2 -z --untracked-files=all` (W-08): each
/// ordinary (`1`), renamed or copied (`2`, counted once by its new path), unmerged (`u`), and
/// untracked (`?`) entry is one path; paths are deduplicated.
pub fn count_changed(output: &str) -> Result<u64, String> {
    let mut paths: BTreeSet<&str> = BTreeSet::new();
    let mut fields = output.split('\0');
    while let Some(field) = fields.next() {
        if field.is_empty() {
            continue;
        }
        // The number of space-separated columns before the path, which may itself hold spaces.
        let (kind, columns) = match field.split_once(' ') {
            Some(("1", _)) => ("1", 9),
            Some(("2", _)) => ("2", 10),
            Some(("u", _)) => ("u", 11),
            Some(("?", _)) => ("?", 2),
            // Ignored entries and headers are not requested; one that appears is not a change.
            Some(("!" | "#", _)) => continue,
            _ => return Err(format!("unexpected status entry {field:?}")),
        };
        let path = field
            .splitn(columns, ' ')
            .nth(columns - 1)
            .filter(|path| !path.is_empty())
            .ok_or_else(|| format!("status entry {field:?} has no path"))?;
        if kind == "2" {
            // The original path of a rename follows as its own field.
            fields
                .next()
                .filter(|original| !original.is_empty())
                .ok_or_else(|| format!("status entry {field:?} has no original path"))?;
        }
        paths.insert(path);
    }
    Ok(paths.len() as u64)
}

/// The records of `worktree list --porcelain -z`: `worktree <path>` starts a record, `branch
/// <refname>` names its branch, an empty field ends it. Other fields (`HEAD`, `detached`, `bare`,
/// `locked`, `prunable`) are skipped.
pub fn parse_worktrees(output: &str) -> Result<Vec<WorktreeRecord>, String> {
    let mut records: Vec<WorktreeRecord> = Vec::new();
    let mut open = false;
    for field in output.split('\0') {
        if field.is_empty() {
            open = false;
        } else if let Some(path) = field.strip_prefix("worktree ") {
            records.push(WorktreeRecord {
                path: PathBuf::from(path),
                branch: None,
            });
            open = true;
        } else if !open {
            return Err(format!("unexpected worktree field {field:?}"));
        } else if let Some(branch) = field.strip_prefix("branch ")
            && let Some(record) = records.last_mut()
        {
            record.branch = Some(branch.to_string());
        }
    }
    Ok(records)
}

/// The lines `<oid> refs/heads/<short>` of `for-each-ref`.
pub fn parse_branches(output: &str) -> Result<Vec<Branch>, String> {
    output
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let malformed = || format!("unexpected branch line {line:?}");
            let (oid, refname) = line.split_once(' ').ok_or_else(malformed)?;
            let tip = ObjectId::parse(oid).ok_or_else(malformed)?;
            let name = refname.strip_prefix(HEADS).ok_or_else(malformed)?;
            Ok(Branch {
                tip,
                name: name.to_string(),
            })
        })
        .collect()
}

/// The integer of `rev-list --count`.
pub fn parse_count(output: &str) -> Result<u64, String> {
    let text = output.trim_end_matches(['\n', '\r']);
    text.parse::<u64>()
        .map_err(|_| format!("unexpected commit count {text:?}"))
}

/// The one object id line of `rev-parse --verify`.
pub fn parse_object_id(output: &str) -> Result<ObjectId, String> {
    let text = output.trim_end_matches(['\n', '\r']);
    ObjectId::parse(text).ok_or_else(|| format!("unexpected object id {text:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "55100d24a492c8a038d7c2018ce0d40b09876d31";
    const B: &str = "0123456789abcdef0123456789abcdef01234567";
    const H: &str = "1 .M N... 100644 100644 100644 aaaa bbbb";

    /// The spec fixture of W-08 (verified on git 2.39.5): `1 .D d`, `1 .M m`, `2 R. r2` + `r`,
    /// `1 MM s`, `? u/a`, `? u/b`.
    #[test]
    fn the_spec_fixture_counts_six_entries() {
        let output = format!(
            "1 .D N... 100644 100644 000000 aaaa bbbb d\0\
             {H} m\0\
             2 R. N... 100644 100644 100644 aaaa bbbb R100 r2\0r\0\
             1 MM N... 100644 100644 100644 aaaa bbbb s\0\
             ? u/a\0? u/b\0"
        );
        assert_eq!(count_changed(&output), Ok(6));
    }

    #[test]
    fn a_clean_tree_has_no_entries() {
        assert_eq!(count_changed(""), Ok(0));
    }

    #[test]
    fn a_path_with_a_space_and_a_newline_is_one_entry() {
        let output = format!("{H} dir/with space\0? new\nline\0");
        assert_eq!(count_changed(&output), Ok(2));
    }

    #[test]
    fn a_rename_counts_once_and_its_original_path_is_not_an_entry() {
        let output = "2 R. N... 100644 100644 100644 aaaa bbbb R100 new name\0old name\0";
        assert_eq!(count_changed(output), Ok(1));
    }

    #[test]
    fn an_unmerged_entry_counts() {
        let output = "u UU N... 100644 100644 100644 100644 aaaa bbbb cccc conflict\0";
        assert_eq!(count_changed(output), Ok(1));
    }

    #[test]
    fn the_same_path_twice_counts_once() {
        let output = format!("{H} f\0? f\0");
        assert_eq!(count_changed(&output), Ok(1));
    }

    #[test]
    fn ignored_entries_and_headers_are_not_changes() {
        assert_eq!(count_changed("! target/x\0# branch.oid abc\0"), Ok(0));
    }

    #[test]
    fn malformed_status_output_is_an_error() {
        for bad in [
            "garbage\0",
            "x y\0",
            "1 .M N... 100644 100644 100644 aaaa bbbb\0",
            "? \0",
            "2 R. N... 100644 100644 100644 aaaa bbbb R100 new\0",
            "2 R. N... 100644 100644 100644 aaaa bbbb R100 new\0\0",
        ] {
            assert!(count_changed(bad).is_err(), "{bad:?}");
        }
    }

    fn record(path: &str, branch: Option<&str>) -> WorktreeRecord {
        WorktreeRecord {
            path: PathBuf::from(path),
            branch: branch.map(str::to_string),
        }
    }

    #[test]
    fn worktree_records_end_at_an_empty_field() {
        let output = format!(
            "worktree /home/dev/api\0HEAD {A}\0branch refs/heads/main\0\0\
             worktree /home/dev/api-oxherd/fix\0HEAD {B}\0branch refs/heads/oxherd/fix\0\0"
        );
        assert_eq!(
            parse_worktrees(&output),
            Ok(vec![
                record("/home/dev/api", Some("refs/heads/main")),
                record("/home/dev/api-oxherd/fix", Some("refs/heads/oxherd/fix")),
            ])
        );
    }

    #[test]
    fn detached_bare_locked_and_prunable_records_have_no_branch() {
        let output = format!(
            "worktree /bare\0bare\0\0\
             worktree /detached\0HEAD {A}\0detached\0\0\
             worktree /locked\0HEAD {A}\0branch refs/heads/x\0locked in use\0prunable gone\0\0"
        );
        assert_eq!(
            parse_worktrees(&output),
            Ok(vec![
                record("/bare", None),
                record("/detached", None),
                record("/locked", Some("refs/heads/x")),
            ])
        );
    }

    #[test]
    fn a_worktree_path_may_hold_spaces_and_newlines() {
        let output = "worktree /a b/c\nd\0HEAD x\0\0";
        assert_eq!(parse_worktrees(output), Ok(vec![record("/a b/c\nd", None)]));
    }

    #[test]
    fn a_last_record_without_its_closing_empty_field_is_kept() {
        assert_eq!(
            parse_worktrees("worktree /w\0branch refs/heads/x\0"),
            Ok(vec![record("/w", Some("refs/heads/x"))])
        );
    }

    #[test]
    fn no_worktrees_is_an_empty_list_and_a_stray_field_is_an_error() {
        assert_eq!(parse_worktrees(""), Ok(Vec::new()));
        assert!(parse_worktrees("branch refs/heads/x\0").is_err());
        assert!(parse_worktrees("worktree /w\0\0HEAD x\0").is_err());
    }

    #[test]
    fn branch_lines_give_the_tip_and_the_short_name() {
        let output = format!("{A} refs/heads/main\n{B} refs/heads/oxherd/fix-login\n");
        assert_eq!(
            parse_branches(&output),
            Ok(vec![
                Branch {
                    tip: ObjectId::parse(A).unwrap(),
                    name: "main".to_string()
                },
                Branch {
                    tip: ObjectId::parse(B).unwrap(),
                    name: "oxherd/fix-login".to_string()
                },
            ])
        );
        assert_eq!(parse_branches(""), Ok(Vec::new()));
    }

    #[test]
    fn malformed_branch_lines_are_errors() {
        for bad in [
            "refs/heads/main\n".to_string(),
            format!("{A}\n"),
            format!("{A} refs/tags/v1\n"),
            "zz refs/heads/main\n".to_string(),
        ] {
            assert!(parse_branches(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_commit_count_is_one_integer_line() {
        assert_eq!(parse_count("3\n"), Ok(3));
        assert_eq!(parse_count("0"), Ok(0));
        for bad in ["", "x\n", "-1\n", "1 2\n"] {
            assert!(parse_count(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn an_object_id_line_is_a_full_id() {
        assert_eq!(
            parse_object_id(&format!("{A}\n")),
            Ok(ObjectId::parse(A).unwrap())
        );
        for bad in ["", "abc\n", &format!("{}\n", A.to_uppercase())] {
            assert!(parse_object_id(bad).is_err(), "{bad:?}");
        }
    }
}
