//! One entry to one JSON line (research R-04, contracts/activity-log-format.md §2).
//!
//! A small encoder rather than `serde_json::to_string`: the field order is fixed per kind,
//! optional fields are left out, and the escaping covers more characters than serde does
//! (FR-011).

use std::fmt::Write as _;
use std::path::Path;
use std::time::SystemTime;

use super::{ControlOutcome, Entry};
use crate::clock::format_rfc3339_millis;

/// The most bytes of one line, including its `\n` (`LogLimit.MAX_ENTRY`).
pub const MAX_ENTRY: usize = 4096;

/// What ends a value that was cut (`LogLimit.TRUNCATION_MARK`, 14 bytes).
pub const TRUNCATION_MARK: &str = "…[truncated]";

/// The line of `entry` at time `at`: a JSON object ending with `\n`, at most [`MAX_ENTRY`] bytes.
/// A longer line has its longest values cut (research R-05).
pub fn encode(at: SystemTime, entry: &Entry) -> Vec<u8> {
    let (kind, mut fields) = fields(entry);
    let time = format_rfc3339_millis(at);
    let mut line = render(&time, kind, &fields);
    if line.len() > MAX_ENTRY {
        cut(&time, kind, &mut fields);
        line = render(&time, kind, &fields);
    }
    line.into_bytes()
}

/// The line of the fields as they are.
fn render(time: &str, kind: &str, fields: &[(&'static str, String)]) -> String {
    let mut line = String::new();
    line.push_str("{\"time\":");
    push_string(&mut line, time);
    line.push_str(",\"kind\":");
    push_string(&mut line, kind);
    for (name, value) in fields {
        let _ = write!(line, ",\"{name}\":");
        push_string(&mut line, value);
    }
    line.push_str("}\n");
    line
}

/// Cuts the values of `fields` until the line fits: the value with the longest encoded length
/// first, and the later field first on a tie, then the next one. `time` and `kind` are not in
/// `fields`, so they are never cut. A cut is at a character boundary of the raw value, so an
/// escape sequence is never split.
fn cut(time: &str, kind: &str, fields: &mut [(&'static str, String)]) {
    let mut order: Vec<usize> = (0..fields.len()).collect();
    order.sort_by(|a, b| {
        encoded_len(&fields[*b].1)
            .cmp(&encoded_len(&fields[*a].1))
            .then(b.cmp(a))
    });
    for index in order {
        let excess = render(time, kind, fields).len().saturating_sub(MAX_ENTRY);
        if excess == 0 {
            break;
        }
        let value = &mut fields[index].1;
        let length = encoded_len(value);
        // A value no longer than the mark would grow by being cut.
        if length > TRUNCATION_MARK.len() {
            *value = shortened(value, length.saturating_sub(excess));
        }
    }
}

/// The longest prefix of `value` that ends at a character boundary and, with the mark, encodes in
/// at most `target` bytes. The mark alone when no prefix does.
fn shortened(value: &str, target: usize) -> String {
    let budget = target.saturating_sub(TRUNCATION_MARK.len());
    let mut used = 0;
    let mut end = 0;
    for (start, character) in value.char_indices() {
        used += encoded_char_len(character);
        if used > budget {
            break;
        }
        end = start + character.len_utf8();
    }
    format!("{}{TRUNCATION_MARK}", &value[..end])
}

/// The bytes `value` takes inside its quotes.
fn encoded_len(value: &str) -> usize {
    value.chars().map(encoded_char_len).sum()
}

/// The bytes `character` takes inside a string value.
fn encoded_char_len(character: char) -> usize {
    match character {
        '"' | '\\' | '\u{8}' | '\t' | '\n' | '\u{c}' | '\r' => 2,
        '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{2028}' | '\u{2029}' => 6,
        other => other.len_utf8(),
    }
}

/// The `kind` of `entry` and its fields after `time` and `kind`, in written order. A field with
/// no value is not in the list.
fn fields(entry: &Entry) -> (&'static str, Vec<(&'static str, String)>) {
    let mut list = Vec::new();
    let kind = match entry {
        Entry::SessionCreated {
            session,
            project,
            tool,
        } => {
            push(&mut list, "session", session);
            push(&mut list, "project", project);
            push(&mut list, "tool", tool.as_str());
            "session_created"
        }
        Entry::SessionStopped { session, project } => {
            push(&mut list, "session", session);
            push_some(&mut list, "project", project.as_deref());
            "session_stopped"
        }
        Entry::SessionDeleted {
            session,
            project,
            workspace,
        } => {
            push(&mut list, "session", session);
            push_some(&mut list, "project", project.as_deref());
            if let Some(workspace) = workspace {
                push(&mut list, "workspace", workspace.outcome.as_str());
                push(&mut list, "branch", &workspace.branch);
                push_path(&mut list, "path", &workspace.path);
            }
            "session_deleted"
        }
        Entry::WorkspaceCreated {
            session,
            project,
            branch,
            path,
        } => {
            workspace_fields(&mut list, session, project, branch, path);
            "workspace_created"
        }
        Entry::WorkspaceRemoved {
            session,
            project,
            branch,
            path,
        } => {
            workspace_fields(&mut list, session, project, branch, path);
            "workspace_removed"
        }
        Entry::PromptSent { session, project } => {
            push(&mut list, "session", session);
            push(&mut list, "project", project);
            "prompt_sent"
        }
        Entry::StatusChanged {
            session,
            project,
            from,
            to,
        } => {
            push(&mut list, "session", session);
            push(&mut list, "project", project);
            push(&mut list, "from", from.as_str());
            push(&mut list, "to", to.as_str());
            "status_changed"
        }
        Entry::Failed {
            action,
            subject,
            message,
        } => {
            push(&mut list, "action", action.as_str());
            push_some(&mut list, "session", subject.session.as_deref());
            push_some(&mut list, "project", subject.project.as_deref());
            push_some(&mut list, "branch", subject.branch.as_deref());
            if let Some(path) = &subject.path {
                push_path(&mut list, "path", path);
            }
            push(&mut list, "message", message);
            "error"
        }
        Entry::PromptFailed {
            session,
            project,
            reason,
        } => {
            push(&mut list, "action", "send_prompt");
            push(&mut list, "session", session);
            push(&mut list, "project", project);
            push(&mut list, "reason", reason.reason());
            "error"
        }
        Entry::ControlRequest {
            verb,
            session,
            outcome,
        } => {
            push(&mut list, "verb", verb.as_str());
            push_some(&mut list, "session", session.as_deref());
            push(&mut list, "outcome", outcome.as_str());
            if let ControlOutcome::Failed(failure) = outcome {
                push(&mut list, "reason", failure.as_str());
            }
            "control_request"
        }
    };
    (kind, list)
}

fn workspace_fields(
    list: &mut Vec<(&'static str, String)>,
    session: &str,
    project: &str,
    branch: &str,
    path: &Path,
) {
    push(list, "session", session);
    push(list, "project", project);
    push(list, "branch", branch);
    push_path(list, "path", path);
}

fn push(list: &mut Vec<(&'static str, String)>, name: &'static str, value: &str) {
    list.push((name, value.to_string()));
}

fn push_some(list: &mut Vec<(&'static str, String)>, name: &'static str, value: Option<&str>) {
    if let Some(value) = value {
        push(list, name, value);
    }
}

fn push_path(list: &mut Vec<(&'static str, String)>, name: &'static str, path: &Path) {
    push(list, name, &path.to_string_lossy());
}

/// Appends `value` as a JSON string. No raw control, DEL, C1, or line-separator character is
/// written, so a value never starts a second line (FR-011).
fn push_string(out: &mut String, value: &str) {
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{2028}' | '\u{2029}' => {
                let _ = write!(out, "\\u{:04x}", u32::from(character));
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::{
        ControlFailure, ControlOutcome, ControlVerb, DeletedWorkspace, ErrorAction, PromptFailure,
        Subject, WorkspaceOutcome,
    };
    use crate::sessions::{SessionStatus, ToolId};
    use std::path::PathBuf;
    use std::time::{Duration, UNIX_EPOCH};

    /// 2026-12-16T23:54:08.123Z
    fn at() -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(1_797_465_248_123)
    }

    const TIME: &str = "2026-12-16T23:54:08.123Z";

    fn text(entry: &Entry) -> String {
        String::from_utf8(encode(at(), entry)).unwrap()
    }

    fn string(value: &str) -> String {
        value.to_string()
    }

    fn deleted(outcome: WorkspaceOutcome) -> Option<DeletedWorkspace> {
        Some(DeletedWorkspace {
            outcome,
            branch: string("oxherd/fix"),
            path: PathBuf::from("/w/fix"),
        })
    }

    /// One entry of every variant, optional fields present.
    fn full_entries() -> Vec<Entry> {
        vec![
            Entry::SessionCreated {
                session: string("fix"),
                project: string("api"),
                tool: ToolId::ClaudeCode,
            },
            Entry::SessionStopped {
                session: string("fix"),
                project: Some(string("api")),
            },
            Entry::SessionDeleted {
                session: string("fix"),
                project: Some(string("api")),
                workspace: deleted(WorkspaceOutcome::PartlyRemoved),
            },
            Entry::WorkspaceCreated {
                session: string("fix"),
                project: string("api"),
                branch: string("oxherd/fix"),
                path: PathBuf::from("/w/fix"),
            },
            Entry::WorkspaceRemoved {
                session: string("fix"),
                project: string("api"),
                branch: string("oxherd/fix"),
                path: PathBuf::from("/w/fix"),
            },
            Entry::PromptSent {
                session: string("fix"),
                project: string("api"),
            },
            Entry::StatusChanged {
                session: string("fix"),
                project: string("api"),
                from: SessionStatus::Starting,
                to: SessionStatus::Working,
            },
            Entry::Failed {
                action: ErrorAction::RemoveWorkspace,
                subject: Subject {
                    session: Some(string("fix")),
                    project: Some(string("api")),
                    branch: Some(string("oxherd/fix")),
                    path: Some(PathBuf::from("/w/fix")),
                },
                message: string("boom"),
            },
            Entry::PromptFailed {
                session: string("fix"),
                project: string("api"),
                reason: PromptFailure::HostRefused,
            },
        ]
    }

    #[test]
    fn time_and_kind_come_first() {
        for entry in full_entries() {
            let line = text(&entry);
            let prefix = format!("{{\"time\":\"{TIME}\",\"kind\":\"");
            assert!(line.starts_with(&prefix), "{line}");
        }
    }

    #[test]
    fn field_order_is_fixed_per_kind() {
        let expected = [
            r#"{"time":"T","kind":"session_created","session":"fix","project":"api","tool":"claude"}"#,
            r#"{"time":"T","kind":"session_stopped","session":"fix","project":"api"}"#,
            r#"{"time":"T","kind":"session_deleted","session":"fix","project":"api","workspace":"partly_removed","branch":"oxherd/fix","path":"/w/fix"}"#,
            r#"{"time":"T","kind":"workspace_created","session":"fix","project":"api","branch":"oxherd/fix","path":"/w/fix"}"#,
            r#"{"time":"T","kind":"workspace_removed","session":"fix","project":"api","branch":"oxherd/fix","path":"/w/fix"}"#,
            r#"{"time":"T","kind":"prompt_sent","session":"fix","project":"api"}"#,
            r#"{"time":"T","kind":"status_changed","session":"fix","project":"api","from":"starting","to":"working"}"#,
            r#"{"time":"T","kind":"error","action":"remove_workspace","session":"fix","project":"api","branch":"oxherd/fix","path":"/w/fix","message":"boom"}"#,
            r#"{"time":"T","kind":"error","action":"send_prompt","session":"fix","project":"api","reason":"the session host refused the input"}"#,
        ];
        let entries = full_entries();
        assert_eq!(entries.len(), expected.len());
        for (entry, expected) in entries.iter().zip(expected) {
            let expected = format!("{}\n", expected.replace("\"T\"", &format!("\"{TIME}\"")));
            assert_eq!(text(entry), expected);
        }
    }

    #[test]
    fn optional_fields_are_left_out_never_null_or_empty() {
        let stopped = Entry::SessionStopped {
            session: string("oxherd-7"),
            project: None,
        };
        assert_eq!(
            text(&stopped),
            format!(
                "{{\"time\":\"{TIME}\",\"kind\":\"session_stopped\",\"session\":\"oxherd-7\"}}\n"
            )
        );
        let deleted = Entry::SessionDeleted {
            session: string("oxherd-7"),
            project: None,
            workspace: None,
        };
        assert_eq!(
            text(&deleted),
            format!(
                "{{\"time\":\"{TIME}\",\"kind\":\"session_deleted\",\"session\":\"oxherd-7\"}}\n"
            )
        );
        let failed = Entry::Failed {
            action: ErrorAction::StopSession,
            subject: Subject::default(),
            message: string("no"),
        };
        assert_eq!(
            text(&failed),
            format!(
                "{{\"time\":\"{TIME}\",\"kind\":\"error\",\"action\":\"stop_session\",\"message\":\"no\"}}\n"
            )
        );
        for line in [text(&stopped), text(&deleted), text(&failed)] {
            assert!(!line.contains("null") && !line.contains("\"\""), "{line}");
        }
    }

    #[test]
    fn every_kind_writes_its_fixed_value() {
        let kinds = [
            "session_created",
            "session_stopped",
            "session_deleted",
            "workspace_created",
            "workspace_removed",
            "prompt_sent",
            "status_changed",
            "error",
            "error",
        ];
        for (entry, kind) in full_entries().iter().zip(kinds) {
            let value: serde_json::Value = serde_json::from_str(&text(entry)).unwrap();
            assert_eq!(value["kind"], kind);
        }
    }

    #[test]
    fn a_line_ends_with_exactly_one_newline() {
        for entry in full_entries() {
            let line = text(&entry);
            assert!(line.ends_with("}\n"), "{line}");
            assert_eq!(line.matches('\n').count(), 1, "{line}");
        }
    }

    /// A failed entry whose message is `message`.
    fn with_message(message: &str) -> Entry {
        Entry::Failed {
            action: ErrorAction::DeleteSession,
            subject: Subject::default(),
            message: string(message),
        }
    }

    fn message_of(line: &str) -> String {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        value["message"].as_str().unwrap().to_string()
    }

    #[test]
    fn escape_table_covers_c0_del_c1_and_line_separators() {
        let named = [
            ('"', "\\\""),
            ('\\', "\\\\"),
            ('\u{8}', "\\b"),
            ('\t', "\\t"),
            ('\n', "\\n"),
            ('\u{c}', "\\f"),
            ('\r', "\\r"),
        ];
        for (character, written) in named {
            let line = text(&with_message(&character.to_string()));
            assert!(
                line.contains(&format!("\"message\":\"{written}\"")),
                "{line}"
            );
        }
        let other_c0 = (0u32..0x20).filter(|code| ![8, 9, 10, 12, 13].contains(code));
        let others = other_c0
            .chain(0x7f..=0x9f)
            .chain([0x2028, 0x2029])
            .map(|code| char::from_u32(code).unwrap());
        for character in others {
            let line = text(&with_message(&character.to_string()));
            let written = format!("\\u{:04x}", u32::from(character));
            assert!(
                line.contains(&format!("\"message\":\"{written}\"")),
                "{line}"
            );
            assert!(!line.contains(character), "raw {character:?} in {line}");
        }
    }

    #[test]
    fn other_characters_are_literal_utf8() {
        let line = text(&with_message("é€😀 /{}[]"));
        assert!(line.contains("\"message\":\"é€😀 /{}[]\""), "{line}");
    }

    #[test]
    fn no_raw_escaped_character_reaches_the_line() {
        let mut every = String::new();
        every.extend((0u32..0x20).filter_map(char::from_u32));
        every.extend((0x7fu32..=0x9f).filter_map(char::from_u32));
        every.push_str("\u{2028}\u{2029}\"\\");
        let line = text(&with_message(&every));
        let body = line.strip_suffix('\n').unwrap();
        assert!(
            body.chars().all(
                |c| !matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{2028}' | '\u{2029}')
            ),
            "{line}"
        );
        assert_eq!(message_of(&line), every);
    }

    #[test]
    fn every_line_parses_back_with_serde_json() {
        for entry in full_entries() {
            let line = text(&entry);
            let value: serde_json::Value = serde_json::from_str(&line).unwrap();
            let object = value.as_object().unwrap();
            assert_eq!(object["time"], TIME);
            assert!(object.values().all(serde_json::Value::is_string));
        }
        let hostile = "a\"b\\c\nd\u{2028}e\u{7f}f\u{85}g\u{1}";
        assert_eq!(message_of(&text(&with_message(hostile))), hostile);
    }

    #[test]
    fn a_path_is_written_lossily() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let entry = Entry::WorkspaceCreated {
            session: string("s"),
            project: string("p"),
            branch: string("b"),
            path: PathBuf::from(OsStr::from_bytes(b"/w/\xffx")),
        };
        let value: serde_json::Value = serde_json::from_str(&text(&entry)).unwrap();
        assert_eq!(value["path"], "/w/\u{fffd}x");
    }

    #[test]
    fn an_unassigned_session_has_no_project_and_each_outcome_is_written() {
        for (outcome, name) in [
            (WorkspaceOutcome::Removed, "removed"),
            (WorkspaceOutcome::PartlyRemoved, "partly_removed"),
            (WorkspaceOutcome::Kept, "kept"),
        ] {
            let entry = Entry::SessionDeleted {
                session: string("fix"),
                project: None,
                workspace: deleted(outcome),
            };
            let value: serde_json::Value = serde_json::from_str(&text(&entry)).unwrap();
            assert_eq!(value["workspace"], name);
            assert_eq!(value["branch"], "oxherd/fix");
            assert_eq!(value["path"], "/w/fix");
            assert!(value.get("project").is_none());
        }
    }

    // ---- truncation (research R-05) ----

    /// A failed entry with `session`, `project`, and `message`.
    fn with_fields(session: &str, project: &str, message: &str) -> Entry {
        Entry::Failed {
            action: ErrorAction::DeleteSession,
            subject: Subject {
                session: Some(string(session)),
                project: Some(string(project)),
                ..Subject::default()
            },
            message: string(message),
        }
    }

    /// The parsed line, after the checks every truncated line must pass.
    fn parsed(entry: &Entry) -> (usize, serde_json::Value) {
        let bytes = encode(at(), entry);
        assert!(bytes.len() <= MAX_ENTRY, "{} bytes", bytes.len());
        assert_eq!(bytes.last(), Some(&b'\n'));
        let line = String::from_utf8(bytes.clone()).expect("a cut never splits a character");
        let value = serde_json::from_str(&line).expect("a cut line is valid JSON");
        (bytes.len(), value)
    }

    fn field<'a>(value: &'a serde_json::Value, name: &str) -> &'a str {
        value[name].as_str().unwrap()
    }

    #[test]
    fn a_line_that_fits_is_not_cut() {
        // A line of exactly 4,096 bytes, `\n` included, keeps every byte.
        let probe = encode(at(), &with_fields("fix", "api", ""));
        let message = "m".repeat(MAX_ENTRY - probe.len());
        let (length, value) = parsed(&with_fields("fix", "api", &message));
        assert_eq!(length, MAX_ENTRY);
        assert_eq!(field(&value, "message"), message);
        // One byte more is cut.
        let message = "m".repeat(MAX_ENTRY - probe.len() + 1);
        let (_, value) = parsed(&with_fields("fix", "api", &message));
        assert!(field(&value, "message").ends_with(TRUNCATION_MARK));
    }

    #[test]
    fn long_message_is_cut_at_a_char_boundary_with_the_mark() {
        // Two-byte characters: the cut may land between a character's bytes.
        let message = "é".repeat(5000);
        let (length, value) = parsed(&with_fields("fix", "api", &message));
        let cut = field(&value, "message");
        let kept = cut
            .strip_suffix(TRUNCATION_MARK)
            .expect("the mark ends the value");
        assert!(!kept.is_empty());
        assert!(kept.chars().all(|character| character == 'é'));
        // The longest prefix that fits: at most one byte of the line is left over.
        assert!(length >= MAX_ENTRY - 1, "{length}");
        // The other fields are whole.
        assert_eq!(field(&value, "session"), "fix");
        assert_eq!(field(&value, "project"), "api");
    }

    #[test]
    fn longest_value_is_cut_first_then_the_next() {
        // The longest value alone absorbs a small excess.
        let (_, value) = parsed(&with_fields(
            &"s".repeat(2500),
            &"p".repeat(2000),
            &"m".repeat(1000),
        ));
        assert!(field(&value, "session").ends_with(TRUNCATION_MARK));
        assert_eq!(field(&value, "project"), "p".repeat(2000));
        assert_eq!(field(&value, "message"), "m".repeat(1000));

        // A value is cut no shorter than the mark. What is still too long is cut from the next
        // longest value: three values of 2,000 bytes leave an excess above one value.
        let (_, value) = parsed(&with_fields(
            &"s".repeat(2000),
            &"p".repeat(2000),
            &"m".repeat(2000),
        ));
        assert_eq!(field(&value, "message"), TRUNCATION_MARK);
        let project = field(&value, "project");
        assert!(project.ends_with(TRUNCATION_MARK));
        assert!(project.len() < 2000);
        assert_eq!(field(&value, "session"), "s".repeat(2000));
    }

    #[test]
    fn tie_cuts_the_later_field_first() {
        let (_, value) = parsed(&with_fields(
            &"s".repeat(3000),
            &"p".repeat(10),
            &"m".repeat(3000),
        ));
        assert_eq!(field(&value, "session"), "s".repeat(3000));
        assert!(field(&value, "message").ends_with(TRUNCATION_MARK));
        assert_eq!(field(&value, "project"), "p".repeat(10));
    }

    #[test]
    fn time_and_kind_are_never_cut() {
        let huge = "x".repeat(100_000);
        let entry = Entry::Failed {
            action: ErrorAction::CreateSession,
            subject: Subject {
                session: Some(huge.clone()),
                project: Some(huge.clone()),
                branch: Some(huge.clone()),
                path: Some(PathBuf::from(&huge)),
            },
            message: huge,
        };
        let line = text(&entry);
        assert!(line.starts_with(&format!("{{\"time\":\"{TIME}\",\"kind\":\"error\",")));
        let (_, value) = parsed(&entry);
        assert_eq!(field(&value, "time"), TIME);
        assert_eq!(field(&value, "kind"), "error");
        assert_eq!(field(&value, "action"), "create_session");
        for name in ["session", "project", "branch", "path", "message"] {
            assert!(field(&value, name).ends_with(TRUNCATION_MARK), "{name}");
        }
    }

    #[test]
    fn truncated_line_is_valid_json_and_at_most_4096_bytes() {
        // Characters of 1 to 4 bytes, and values whose escapes are 2 to 6 bytes: for every
        // length around the limit the line is valid, within the limit, and an escape sequence
        // is never split.
        let samples = [
            "é", "€", "😀", "\"", "\\", "\n", "\u{1}", "\u{7f}", "\u{85}", "\u{2028}",
        ];
        for sample in samples {
            for count in [600, 1000, 1300, 2000, 4090, 4100, 5000] {
                let message = sample.repeat(count);
                let (length, value) = parsed(&with_fields("fix", "api", &message));
                let cut = field(&value, "message");
                if let Some(kept) = cut.strip_suffix(TRUNCATION_MARK) {
                    assert!(message.starts_with(kept), "{sample:?} x {count}");
                    assert!(length >= MAX_ENTRY - 6, "{sample:?} x {count}: {length}");
                } else {
                    assert_eq!(cut, message, "{sample:?} x {count}");
                }
            }
        }
    }

    #[test]
    fn limits_are_declared() {
        assert_eq!(MAX_ENTRY, 4096);
        assert_eq!(TRUNCATION_MARK.len(), 14);
    }

    fn control(verb: ControlVerb, session: Option<&str>, outcome: ControlOutcome) -> Entry {
        Entry::ControlRequest {
            verb,
            session: session.map(string),
            outcome,
        }
    }

    #[test]
    fn control_request_lines_match_the_contract_examples() {
        let at = |millis: u64| UNIX_EPOCH + Duration::from_millis(1_797_501_600_000 + millis);
        let cases = [
            (
                at(0),
                control(ControlVerb::List, None, ControlOutcome::Ok),
                r#"{"time":"2026-12-17T10:00:00.000Z","kind":"control_request","verb":"list","outcome":"ok"}"#,
            ),
            (
                at(1250),
                control(
                    ControlVerb::Output,
                    Some("web/fix-login"),
                    ControlOutcome::Ok,
                ),
                r#"{"time":"2026-12-17T10:00:01.250Z","kind":"control_request","verb":"output","session":"web/fix-login","outcome":"ok"}"#,
            ),
            (
                at(2500),
                control(
                    ControlVerb::Output,
                    Some("nope"),
                    ControlOutcome::Failed(ControlFailure::UnknownSession),
                ),
                r#"{"time":"2026-12-17T10:00:02.500Z","kind":"control_request","verb":"output","session":"nope","outcome":"failed","reason":"unknown_session"}"#,
            ),
            (
                at(3000),
                control(
                    ControlVerb::Unknown,
                    None,
                    ControlOutcome::Failed(ControlFailure::MalformedRequest),
                ),
                r#"{"time":"2026-12-17T10:00:03.000Z","kind":"control_request","verb":"unknown","outcome":"failed","reason":"malformed_request"}"#,
            ),
        ];
        for (time, entry, expected) in cases {
            let line = String::from_utf8(encode(time, &entry)).unwrap();
            assert_eq!(line, format!("{expected}\n"));
        }
    }

    /// The five example lines of contracts/activity-log.md §1 (feature 022).
    #[test]
    fn control_request_lines_of_the_acting_verbs_match_the_contract_examples() {
        let at = |millis: u64| UNIX_EPOCH + Duration::from_millis(1_797_501_600_000 + millis);
        let cases = [
            (
                at(0),
                control(ControlVerb::Send, Some("fix-login"), ControlOutcome::Ok),
                r#"{"time":"2026-12-17T10:00:00.000Z","kind":"control_request","verb":"send","session":"fix-login","outcome":"ok"}"#,
            ),
            (
                at(1000),
                control(
                    ControlVerb::Spawn,
                    Some("api/fix-login"),
                    ControlOutcome::Ok,
                ),
                r#"{"time":"2026-12-17T10:00:01.000Z","kind":"control_request","verb":"spawn","session":"api/fix-login","outcome":"ok"}"#,
            ),
            (
                at(2000),
                control(
                    ControlVerb::Spawn,
                    Some("api/x y"),
                    ControlOutcome::Failed(ControlFailure::SessionLimit),
                ),
                r#"{"time":"2026-12-17T10:00:02.000Z","kind":"control_request","verb":"spawn","session":"api/x y","outcome":"failed","reason":"session_limit"}"#,
            ),
            (
                at(3000),
                control(ControlVerb::Stop, Some("fix-login"), ControlOutcome::Ok),
                r#"{"time":"2026-12-17T10:00:03.000Z","kind":"control_request","verb":"stop","session":"fix-login","outcome":"ok"}"#,
            ),
            (
                at(4000),
                control(
                    ControlVerb::Send,
                    Some("old"),
                    ControlOutcome::Failed(ControlFailure::SessionEnded),
                ),
                r#"{"time":"2026-12-17T10:00:04.000Z","kind":"control_request","verb":"send","session":"old","outcome":"failed","reason":"session_ended"}"#,
            ),
            (
                at(5000),
                control(
                    ControlVerb::Send,
                    Some("oxherd-main"),
                    ControlOutcome::Failed(ControlFailure::MainSession),
                ),
                r#"{"time":"2026-12-17T10:00:05.000Z","kind":"control_request","verb":"send","session":"oxherd-main","outcome":"failed","reason":"main_session"}"#,
            ),
            (
                at(6000),
                control(
                    ControlVerb::Stop,
                    Some("oxherd-main"),
                    ControlOutcome::Failed(ControlFailure::MainSession),
                ),
                r#"{"time":"2026-12-17T10:00:06.000Z","kind":"control_request","verb":"stop","session":"oxherd-main","outcome":"failed","reason":"main_session"}"#,
            ),
        ];
        for (time, entry, expected) in cases {
            let line = String::from_utf8(encode(time, &entry)).unwrap();
            assert_eq!(line, format!("{expected}\n"));
        }
    }

    #[test]
    fn every_control_verb_writes_its_value() {
        let verbs = [
            (ControlVerb::List, "list"),
            (ControlVerb::Output, "output"),
            (ControlVerb::Send, "send"),
            (ControlVerb::Spawn, "spawn"),
            (ControlVerb::Stop, "stop"),
            (ControlVerb::Unknown, "unknown"),
        ];
        for (verb, written) in verbs {
            let value: serde_json::Value =
                serde_json::from_str(&text(&control(verb, None, ControlOutcome::Ok))).unwrap();
            assert_eq!(value["verb"], written);
        }
    }

    #[test]
    fn every_control_failure_writes_its_reason() {
        let reasons = [
            (ControlFailure::UnknownSession, "unknown_session"),
            (ControlFailure::AmbiguousSession, "ambiguous_session"),
            (ControlFailure::ScreenUnreadable, "screen_unreadable"),
            (ControlFailure::OutputGone, "output_gone"),
            (ControlFailure::MalformedRequest, "malformed_request"),
            (ControlFailure::UnknownVerb, "unknown_verb"),
            (ControlFailure::BadName, "bad_name"),
            (ControlFailure::AnswerNotWritten, "answer_not_written"),
            (ControlFailure::SessionEnded, "session_ended"),
            (ControlFailure::SessionStopping, "session_stopping"),
            (ControlFailure::PromptAlreadyHeld, "prompt_already_held"),
            (ControlFailure::UnassignedSession, "unassigned_session"),
            (ControlFailure::BadPrompt, "bad_prompt"),
            (ControlFailure::UnknownProject, "unknown_project"),
            (ControlFailure::AmbiguousProject, "ambiguous_project"),
            (ControlFailure::ProjectMissing, "project_missing"),
            (ControlFailure::ToolUnavailable, "tool_unavailable"),
            (ControlFailure::SessionLimit, "session_limit"),
            (ControlFailure::InvalidName, "invalid_name"),
            (ControlFailure::WorkspaceFailed, "workspace_failed"),
            (ControlFailure::HostFailed, "host_failed"),
            (ControlFailure::SignalFailed, "signal_failed"),
            (ControlFailure::NotSaved, "not_saved"),
            (ControlFailure::MainSession, "main_session"),
        ];
        for (failure, reason) in reasons {
            let entry = control(ControlVerb::Unknown, None, ControlOutcome::Failed(failure));
            let value: serde_json::Value = serde_json::from_str(&text(&entry)).unwrap();
            assert_eq!(value["outcome"], "failed");
            assert_eq!(value["reason"], reason);
        }
    }

    #[test]
    fn a_control_session_argument_is_escaped_and_cut_like_any_field() {
        let argument = format!("a\"b\n\u{1b}[31m{}", "x".repeat(5000));
        let entry = control(ControlVerb::Output, Some(&argument), ControlOutcome::Ok);
        let (length, value) = parsed(&entry);
        assert!(length <= MAX_ENTRY, "{length}");
        let session = field(&value, "session");
        assert!(session.starts_with("a\"b\n\u{1b}[31mxxx"), "{session:?}");
        assert!(session.ends_with(TRUNCATION_MARK), "{session:?}");
        assert!(!text(&entry).trim_end().contains('\n'));
    }

    #[test]
    fn a_control_line_has_no_field_for_screen_text_or_the_request_body() {
        let entry = control(ControlVerb::Output, Some("web/fix"), ControlOutcome::Ok);
        let value: serde_json::Value = serde_json::from_str(&text(&entry)).unwrap();
        let mut names: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        names.sort_unstable();
        assert_eq!(names, ["kind", "outcome", "session", "time", "verb"]);
    }

    /// A failed acting entry has the same fields plus the reason: nothing can hold prompt text.
    #[test]
    fn an_acting_control_line_has_no_field_for_prompt_text() {
        let entry = control(
            ControlVerb::Send,
            Some("web/fix"),
            ControlOutcome::Failed(ControlFailure::BadPrompt),
        );
        let value: serde_json::Value = serde_json::from_str(&text(&entry)).unwrap();
        let mut names: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        names.sort_unstable();
        assert_eq!(
            names,
            ["kind", "outcome", "reason", "session", "time", "verb"]
        );
    }
}
