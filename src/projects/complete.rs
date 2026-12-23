//! Tab completion of directory paths in the Add project input: parsing, filtering, ordering and messages.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::PathKey;
use super::path::{PathContext, PathError, expand_path};
use super::probe::RawEntry;

/// One directory the Tab key can complete the last segment to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// Valid UTF-8 without control characters; written into the text as is.
    pub name: String,
    /// The directory is already a registered project.
    pub added: bool,
}

/// What a Tab press does with the text (contracts/completion.md §1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabPlan {
    /// The text gets `/`; no read.
    Append,
    /// The text cannot be completed; the lines are those of Enter for the same error.
    Refuse(PathError),
    /// List `dir`; `dir_part` is written back unchanged.
    Read {
        dir: PathBuf,
        dir_part: String,
        segment: String,
    },
}

/// What the entries of a directory make of the segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabResult {
    /// The text stays as it is.
    NoMatch,
    /// The text becomes `dir_part + name + "/"`.
    Single(String),
    /// The text becomes `dir_part + prefix`; the candidates are listed.
    Several {
        prefix: String,
        candidates: Vec<Candidate>,
    },
}

/// Splits `text` at its last `/`: the directory part up to and including it (empty without one),
/// and the segment after it.
pub fn split(text: &str) -> (&str, &str) {
    match text.rfind('/') {
        Some(slash) => text.split_at(slash + 1),
        None => ("", text),
    }
}

/// Decides what Tab does with `text`, wherever the cursor is. Touches no file.
pub fn plan_tab(text: &str, ctx: &PathContext) -> TabPlan {
    if text.chars().any(char::is_control) {
        return TabPlan::Refuse(PathError::ControlCharacters);
    }
    if text.trim_start() == "~" {
        return TabPlan::Append;
    }
    let (dir_part, segment) = split(text);
    if segment == ".." {
        return TabPlan::Append;
    }
    match expand_path(dir_part, ctx) {
        Ok(dir) => TabPlan::Read {
            // `src/` joins as `<launch>/src/`; the messages name the directory without the slash.
            dir: dir.components().collect(),
            dir_part: dir_part.to_string(),
            segment: segment.to_string(),
        },
        // The directory part alone may be empty: name the whole text, as Enter would.
        Err(PathError::LaunchDirUnavailable { .. }) => {
            TabPlan::Refuse(PathError::LaunchDirUnavailable {
                entered: text.trim().to_string(),
            })
        }
        Err(error) => TabPlan::Refuse(error),
    }
}

/// The directories among `entries` that `segment` is a prefix of, in code-point order. Hidden
/// names are offered only for a segment that starts with `.`; the match is case-sensitive; a name
/// that is not UTF-8 or holds a control character is left out.
pub fn candidates(entries: &[RawEntry], segment: &str) -> Vec<Candidate> {
    let show_hidden = segment.starts_with('.');
    let mut found: Vec<Candidate> = entries
        .iter()
        .filter(|entry| entry.is_dir)
        .filter_map(|entry| entry.name.to_str())
        .filter(|name| !name.chars().any(char::is_control))
        .filter(|name| show_hidden || !name.starts_with('.'))
        .filter(|name| name.starts_with(segment))
        .map(|name| Candidate {
            name: name.to_string(),
            added: false,
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// The longest prefix, in characters, that every candidate starts with.
pub fn common_prefix(candidates: &[Candidate]) -> String {
    let Some((first, rest)) = candidates.split_first() else {
        return String::new();
    };
    let mut prefix: Vec<char> = first.name.chars().collect();
    for candidate in rest {
        let shared = prefix
            .iter()
            .zip(candidate.name.chars())
            .take_while(|(a, b)| **a == *b)
            .count();
        prefix.truncate(shared);
    }
    prefix.into_iter().collect()
}

/// What Tab does with the entries read for `segment`.
pub fn outcome(entries: &[RawEntry], segment: &str) -> TabResult {
    let mut found = candidates(entries, segment);
    match found.len() {
        0 => TabResult::NoMatch,
        1 => TabResult::Single(found.remove(0).name),
        _ => TabResult::Several {
            prefix: common_prefix(&found),
            candidates: found,
        },
    }
}

/// Sets `added` on the candidates whose directory under `canonical` is a registered project
/// (contracts/completion.md §4). Without a canonical path nothing is marked. Links among the
/// candidates are not resolved.
pub fn mark_added(
    candidates: &mut [Candidate],
    canonical: Option<&Path>,
    registered: &HashSet<PathKey>,
) {
    let Some(canonical) = canonical else {
        return;
    };
    for candidate in candidates {
        candidate.added = canonical
            .join(&candidate.name)
            .to_str()
            .is_some_and(|path| registered.contains(&PathKey::of(path)));
    }
}

/// No directory starts with `segment` in `dir`.
pub fn no_match_lines(dir: &Path, segment: &str) -> Vec<String> {
    if segment.is_empty() {
        vec![format!(
            "No directories in {}. The text was not changed.",
            dir.display()
        )]
    } else {
        vec![format!(
            "No directory in {} starts with \"{segment}\". The text was not changed.",
            dir.display()
        )]
    }
}

/// The read of `dir` failed with the OS text `os`.
pub fn read_failed_lines(dir: &Path, os: &str) -> Vec<String> {
    let mut lines = vec![format!(
        "Cannot read {}. The text was not changed. Check the path, or press Esc to cancel.",
        dir.display()
    )];
    lines.extend(os.lines().map(str::to_string));
    lines
}

/// The read of `dir` did not answer in time.
pub fn timeout_lines(dir: &Path) -> Vec<String> {
    vec![format!(
        "{} did not answer within 2 seconds. The text was not changed. Press Tab to try again, or press Esc to cancel.",
        dir.display()
    )]
}

/// The listing of `dir` stopped at the read limit.
pub fn partial_lines(dir: &Path) -> Vec<String> {
    vec![format!(
        "Only the first 5,000 entries of {} were read; the list may be incomplete.",
        dir.display()
    )]
}

/// A read of `dir` is under way.
pub fn reading_lines(dir: &Path) -> Vec<String> {
    vec![format!("Reading {}…", dir.display())]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    fn ctx() -> PathContext {
        PathContext {
            home: Some(PathBuf::from("/home/dev")),
            launch_dir: Some(PathBuf::from("/work")),
        }
    }

    fn read(dir: &str, dir_part: &str, segment: &str) -> TabPlan {
        TabPlan::Read {
            dir: PathBuf::from(dir),
            dir_part: dir_part.to_string(),
            segment: segment.to_string(),
        }
    }

    #[test]
    fn plan_tab_follows_the_table() {
        let cases = [
            ("~/co", read("/home/dev", "~/", "co")),
            ("~", TabPlan::Append),
            ("  ~", TabPlan::Append),
            ("..", TabPlan::Append),
            ("../", read("/work/..", "../", "")),
            ("src/", read("/work/src", "src/", "")),
            ("", read("/work", "", "")),
            ("~bob/", read("/work/~bob", "~bob/", "")),
            ("  ~/co", read("/home/dev", "  ~/", "co")),
            ("a/b/c", read("/work/a/b", "a/b/", "c")),
            ("/abs/x", read("/abs", "/abs/", "x")),
        ];
        for (text, expected) in cases {
            assert_eq!(plan_tab(text, &ctx()), expected, "text {text:?}");
        }
    }

    #[test]
    fn plan_tab_refuses_what_cannot_be_resolved() {
        let no_home = PathContext {
            home: None,
            launch_dir: Some(PathBuf::from("/work")),
        };
        let no_launch = PathContext {
            home: Some(PathBuf::from("/home/dev")),
            launch_dir: None,
        };
        assert_eq!(
            plan_tab("~/a", &no_home),
            TabPlan::Refuse(PathError::HomeUnavailable)
        );
        assert_eq!(
            plan_tab("co", &no_launch),
            TabPlan::Refuse(PathError::LaunchDirUnavailable {
                entered: "co".to_string()
            })
        );
        assert_eq!(
            plan_tab("a\u{7}b", &ctx()),
            TabPlan::Refuse(PathError::ControlCharacters)
        );
    }

    #[test]
    fn a_control_character_wins_over_dot_dot() {
        assert_eq!(
            plan_tab("\u{7}..", &ctx()),
            TabPlan::Refuse(PathError::ControlCharacters)
        );
        assert_eq!(
            plan_tab("..\u{7}", &ctx()),
            TabPlan::Refuse(PathError::ControlCharacters)
        );
    }

    #[test]
    fn split_cuts_after_the_last_slash() {
        assert_eq!(split("~/co"), ("~/", "co"));
        assert_eq!(split("co"), ("", "co"));
        assert_eq!(split("a/b/"), ("a/b/", ""));
        assert_eq!(split(""), ("", ""));
        assert_eq!(split("a b/c d "), ("a b/", "c d "));
    }

    fn dir(name: &str) -> RawEntry {
        RawEntry {
            name: OsString::from(name),
            is_dir: true,
        }
    }

    fn file(name: &str) -> RawEntry {
        RawEntry {
            name: OsString::from(name),
            is_dir: false,
        }
    }

    fn names(found: &[Candidate]) -> Vec<&str> {
        found.iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn files_are_never_offered() {
        let entries = [dir("code"), file("codex.txt")];
        assert_eq!(names(&candidates(&entries, "co")), ["code"]);
    }

    #[test]
    fn hidden_names_are_offered_only_for_a_dot_segment() {
        let entries = [dir(".git"), dir(".config"), dir("src")];
        assert_eq!(names(&candidates(&entries, "")), ["src"]);
        assert_eq!(names(&candidates(&entries, ".")), [".config", ".git"]);
        assert_eq!(names(&candidates(&entries, ".g")), [".git"]);
    }

    #[test]
    fn the_prefix_match_is_case_sensitive() {
        let entries = [dir("Code"), dir("code")];
        assert_eq!(names(&candidates(&entries, "co")), ["code"]);
        assert_eq!(names(&candidates(&entries, "Co")), ["Code"]);
    }

    #[test]
    fn candidates_are_in_code_point_order() {
        let entries = [dir("b"), dir("a"), dir("B")];
        assert_eq!(names(&candidates(&entries, "")), ["B", "a", "b"]);
    }

    #[test]
    fn a_multibyte_prefix_matches() {
        let entries = [dir("héa"), dir("hèb"), dir("héb")];
        assert_eq!(names(&candidates(&entries, "hé")), ["héa", "héb"]);
    }

    #[test]
    fn a_name_that_is_not_utf8_is_left_out() {
        let bad = RawEntry {
            name: OsString::from_vec(vec![b'a', 0xff, b'b']),
            is_dir: true,
        };
        let entries = [bad, dir("ab")];
        assert_eq!(names(&candidates(&entries, "a")), ["ab"]);
    }

    #[test]
    fn a_name_with_a_control_character_is_left_out() {
        let entries = [dir("a\nb"), dir("a\u{7}"), dir("ab")];
        assert_eq!(names(&candidates(&entries, "a")), ["ab"]);
    }

    #[test]
    fn a_name_with_a_space_is_kept_as_it_is() {
        let entries = [dir("my project"), dir("my-project")];
        assert_eq!(
            names(&candidates(&entries, "my")),
            ["my project", "my-project"]
        );
    }

    #[test]
    fn candidates_start_unmarked() {
        let entries = [dir("a")];
        assert!(!candidates(&entries, "")[0].added);
    }

    fn named(list: &[&str]) -> Vec<Candidate> {
        list.iter()
            .map(|name| Candidate {
                name: (*name).to_string(),
                added: false,
            })
            .collect()
    }

    #[test]
    fn the_common_prefix_is_taken_on_characters() {
        assert_eq!(common_prefix(&named(&["héa", "héb"])), "hé");
        assert_eq!(common_prefix(&named(&["code-a", "code-b"])), "code-");
        assert_eq!(common_prefix(&named(&["a", "b"])), "");
        assert_eq!(common_prefix(&named(&["abc", "abc2"])), "abc");
        assert_eq!(common_prefix(&named(&["only"])), "only");
        assert_eq!(common_prefix(&[]), "");
    }

    #[test]
    fn outcome_is_no_match_single_or_several() {
        let entries = [dir("code-a"), dir("code-b"), dir("notes"), file("x")];
        assert_eq!(outcome(&entries, "zz"), TabResult::NoMatch);
        assert_eq!(
            outcome(&entries, "no"),
            TabResult::Single("notes".to_string())
        );
        assert_eq!(
            outcome(&entries, "co"),
            TabResult::Several {
                prefix: "code-".to_string(),
                candidates: named(&["code-a", "code-b"]),
            }
        );
    }

    #[test]
    fn several_keeps_the_segment_when_the_prefix_adds_nothing() {
        let entries = [dir("a1"), dir("b1")];
        let TabResult::Several { prefix, .. } = outcome(&entries, "") else {
            panic!("expected several");
        };
        assert_eq!(prefix, "");
    }

    #[test]
    fn the_messages_are_exact() {
        let dir = Path::new("/home/dev");
        assert_eq!(
            no_match_lines(dir, "zz"),
            ["No directory in /home/dev starts with \"zz\". The text was not changed."]
        );
        assert_eq!(
            no_match_lines(dir, ""),
            ["No directories in /home/dev. The text was not changed."]
        );
        assert_eq!(
            read_failed_lines(dir, "Permission denied (os error 13)"),
            [
                "Cannot read /home/dev. The text was not changed. Check the path, or press Esc to cancel.",
                "Permission denied (os error 13)",
            ]
        );
        assert_eq!(
            timeout_lines(dir),
            [
                "/home/dev did not answer within 2 seconds. The text was not changed. Press Tab to try again, or press Esc to cancel."
            ]
        );
        assert_eq!(
            partial_lines(dir),
            ["Only the first 5,000 entries of /home/dev were read; the list may be incomplete."]
        );
        assert_eq!(reading_lines(dir), ["Reading /home/dev…"]);
    }
}
