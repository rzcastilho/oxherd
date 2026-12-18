//! The main session: one always-on agent, `oxherd-main`, that manages the others (feature 023). Holds
//! its model, the launch plan and the fixed texts written into its folder.

use std::fmt;
use std::path::Path;

use crate::session_host::{Liveness, MAIN_HANDLE, PaneInfo};
use crate::sessions::{SessionStatus, ToolId};
use crate::store::StoredMain;

/// The one global agent (data-model.md §1). It is not a `Session` record: it has no project, no
/// workspace and no id, so the limit, the counts, the Waiting flags, the `list` document and the
/// activity log leave it out by construction (plan.md P-A1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MainSession {
    /// Fixed at create, or taken from the record or `choose_tool` for a reused session (C-27).
    pub tool: ToolId,
    pub status: SessionStatus,
    /// Seconds since the epoch of the last status change.
    pub status_since: Option<u64>,
    /// Seconds since the epoch of the create (of the adopting launch, for a reused session).
    pub created_at: u64,
}

impl MainSession {
    /// A session that was just created or adopted: Starting, since `now`.
    pub fn starting(tool: ToolId, now: u64) -> Self {
        Self {
            tool,
            status: SessionStatus::Starting,
            status_since: Some(now),
            created_at: now,
        }
    }
}

impl From<&MainSession> for StoredMain {
    fn from(main: &MainSession) -> Self {
        Self {
            tool: main.tool.as_str().to_string(),
            status: main.status.as_str().to_string(),
            status_since: main.status_since,
            created_at: main.created_at,
        }
    }
}

/// The record as a session. `None` for a tool or status this build does not know; the store has
/// already dropped such a record, so the case does not arise from a loaded state.
impl TryFrom<&StoredMain> for MainSession {
    type Error = ();

    fn try_from(stored: &StoredMain) -> Result<Self, ()> {
        Ok(Self {
            tool: ToolId::parse(&stored.tool).ok_or(())?,
            status: SessionStatus::parse(&stored.status).ok_or(())?,
            status_since: stored.status_since,
            created_at: stored.created_at,
        })
    }
}

/// The tool of the main session: the default tool when it is installed, else the first installed
/// one in `SESSION_TOOLS` order. `None` when no tool is installed (data-model.md §5, C-5).
pub fn choose_tool(default: Option<ToolId>, installed: &[ToolId]) -> Option<ToolId> {
    default
        .filter(|tool| installed.contains(tool))
        .or_else(|| installed.first().copied())
}

/// What the host says about `oxherd-main` at launch (data-model.md §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// The pane process runs.
    Alive,
    /// The handle exists but its pane is dead.
    DeadPane,
    /// No handle, or no server.
    Absent,
    /// The host could not be asked.
    Unknown,
}

impl Presence {
    /// The presence of `oxherd-main` in one host answer.
    pub fn of(liveness: &Liveness) -> Self {
        match liveness {
            Liveness::Listing(panes) => match panes.get(MAIN_HANDLE) {
                Some(PaneInfo { dead: false, .. }) => Self::Alive,
                Some(PaneInfo { dead: true, .. }) => Self::DeadPane,
                None => Self::Absent,
            },
            Liveness::NoServer => Self::Absent,
            Liveness::Unknown(..) => Self::Unknown,
        }
    }
}

/// What the launch does about the main session (data-model.md §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchPlan {
    /// The setting is off: no row, nothing created. `live_notice` when a session still runs.
    Off { live_notice: bool },
    /// The host could not be asked: no row and no create in this launch (P-A4).
    HostUnknown,
    /// The session runs: show it. `record` is false when the record has to be saved (C-27).
    Reuse { tool: ToolId, record: bool },
    /// No tool is installed: no row, nothing created, the session (if any) is left alone.
    NoTool,
    /// Create the session in the first tick; `replace` removes a dead pane first.
    Create { replace: bool },
}

/// The launch decision, one row of the table of data-model.md §6. It never plans more than one
/// create.
pub fn plan_launch(
    enabled: bool,
    presence: Presence,
    record: Option<&StoredMain>,
    installed: &[ToolId],
    default: Option<ToolId>,
) -> LaunchPlan {
    if !enabled {
        return LaunchPlan::Off {
            live_notice: presence == Presence::Alive,
        };
    }
    let chosen = choose_tool(default, installed);
    match presence {
        Presence::Unknown => LaunchPlan::HostUnknown,
        Presence::Alive => {
            let saved = record.and_then(|stored| ToolId::parse(&stored.tool));
            match (saved, chosen) {
                (Some(tool), _) => LaunchPlan::Reuse { tool, record: true },
                (None, Some(tool)) => LaunchPlan::Reuse {
                    tool,
                    record: false,
                },
                (None, None) => LaunchPlan::NoTool,
            }
        }
        Presence::DeadPane | Presence::Absent => match chosen {
            Some(_) => LaunchPlan::Create {
                replace: presence == Presence::DeadPane,
            },
            None => LaunchPlan::NoTool,
        },
    }
}

/// The path of the oxherd program cannot be written into the instruction files because it is not
/// UTF-8 (plan.md P-A6). The create fails with one notice instead of writing a wrong path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgramPathNotUtf8;

impl fmt::Display for ProgramPathNotUtf8 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the path of the oxherd program is not valid UTF-8")
    }
}

impl std::error::Error for ProgramPathNotUtf8 {}

/// `path` as text, for the instruction file and the permission rules.
pub fn program_text(path: &Path) -> Result<&str, ProgramPathNotUtf8> {
    path.to_str().ok_or(ProgramPathNotUtf8)
}

/// The text of `CLAUDE.md` and `AGENTS.md` for the program at `oxherd`: fixed text and that path,
/// nothing else (contracts/main-folder.md §3, FR-017). Each place the path appears is a Markdown
/// code span (research MS-11).
pub fn instructions(oxherd: &Path) -> Result<String, ProgramPathNotUtf8> {
    let program = program_text(oxherd)?;
    let command = |rest: &str| code_span(&format!("{program} ctl {rest}"));
    let places = [
        ("@PROGRAM@", code_span(program)),
        ("@LIST@", command("list")),
        ("@OUTPUT@", command("output api/fix-login")),
        (
            "@SEND@",
            command("send api/fix-login \"run the tests again\""),
        ),
        (
            "@SPAWN@",
            command("spawn api fix-login --prompt \"fix the login bug\""),
        ),
        ("@STOP@", command("stop api/fix-login")),
    ];
    // One pass over the template, so text a place brings in (a path that reads like a marker) is
    // never read as a marker.
    let mut text = String::with_capacity(INSTRUCTIONS.len() + 6 * program.len());
    let mut rest = INSTRUCTIONS;
    while let Some(at) = rest.find('@') {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        match places.iter().find(|(marker, _)| rest.starts_with(marker)) {
            Some((marker, value)) => {
                text.push_str(value);
                rest = &rest[marker.len()..];
            }
            None => {
                text.push('@');
                rest = &rest[1..];
            }
        }
    }
    text.push_str(rest);
    Ok(text)
}

/// The default `POLICY.md`, written only when it is missing (contracts/main-folder.md §4.1).
pub fn policy_default() -> &'static str {
    POLICY
}

/// The default `LEARNINGS.md`, written only when it is missing (contracts/main-folder.md §4.2).
pub fn learnings_header() -> &'static str {
    LEARNINGS
}

/// `content` as a CommonMark code span: the fence is one backtick longer than the longest run of
/// backticks inside, and a space pads a content that starts or ends with a backtick.
fn code_span(content: &str) -> String {
    let longest = content.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let pad = if content.starts_with('`') || content.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{content}{pad}{fence}")
}

const INSTRUCTIONS: &str = "# Main session

You are the main session of oxherd. oxherd is a terminal manager that runs coding agents in
sessions, one per task, each in its own project. Your job is to help the developer keep track of
those sessions and act on them when the developer asks you to.

Before anything else, read `POLICY.md` and `LEARNINGS.md` in this folder. `POLICY.md` says what
you may decide alone and what you must bring to the developer. Append what you learn to
`LEARNINGS.md`.

## Control commands

The oxherd program is @PROGRAM@. Run it with these commands; each prints one JSON document.

- List every project and session: @LIST@
- Read the screen or final output of a session: @OUTPUT@
- Type a prompt into a session and submit it: @SEND@
- Start a session in a registered project: @SPAWN@
- End a session: @STOP@

A session is named `<session>`, `<project>/<session>`, or `<project directory>/<session>`.

`send` reports that the session host accepted the input, not that the agent read it. Confirm with
`output` before you rely on it.

## Messages from the manager

oxherd sends you short messages about the other sessions. They come from the manager, not
from the developer, and they are news, not orders.

- `[EVENT]` says that one session stopped working, for example:
  `[EVENT] api/fix-login: working -> waiting`
- `[HEARTBEAT]` sums up what changed since the last one, for example:

      [HEARTBEAT] last 15 min
      - started: web/ui
      - ended: api/old-task
      - waiting: api/fix-login for 12 min

One message can hold several lines. For each session named, look at it with the control
commands, then do one of these: answer a routine question as POLICY.md allows, start the next
task, or bring the decision to the developer.

## Asking for the developer

When you need the developer, end your reply with one line that starts with `NEED:`, for
example `NEED: approve the database migration for api/fix-login?`. The manager then shows you
as Waiting and rings the bell. Do not escalate routine matters.

## What you do not do

You never delete sessions or workspaces, and you never merge, rebase, or push. The developer does
those. When one of them is needed, say so and stop.

`spawn` and `stop` may ask the developer for approval before they run. Wait for the answer.
";

const POLICY: &str = "# Policy

Edit this file to change what the main session may do on its own. oxherd writes it only when it
is missing, so your edits are kept.

## You may do alone

- List sessions and read their output.
- Report the status of sessions to the developer.

## Bring to the developer first

- Anything that deletes, merges, rebases, or pushes.
- Anything that spends money or starts or stops sessions.
- Anything with consequences the developer would want to choose.
";

const LEARNINGS: &str = "# Learnings

The main session appends its notes here, newest last. oxherd writes this file only when it is
missing, so the notes are kept.
";

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    /// `contracts/main-folder.md` §3, with `<OXHERD>` where the program path goes.
    const INSTRUCTIONS: &str = "# Main session

You are the main session of oxherd. oxherd is a terminal manager that runs coding agents in
sessions, one per task, each in its own project. Your job is to help the developer keep track of
those sessions and act on them when the developer asks you to.

Before anything else, read `POLICY.md` and `LEARNINGS.md` in this folder. `POLICY.md` says what
you may decide alone and what you must bring to the developer. Append what you learn to
`LEARNINGS.md`.

## Control commands

The oxherd program is `<OXHERD>`. Run it with these commands; each prints one JSON document.

- List every project and session: `<OXHERD> ctl list`
- Read the screen or final output of a session: `<OXHERD> ctl output api/fix-login`
- Type a prompt into a session and submit it: `<OXHERD> ctl send api/fix-login \"run the tests again\"`
- Start a session in a registered project: `<OXHERD> ctl spawn api fix-login --prompt \"fix the login bug\"`
- End a session: `<OXHERD> ctl stop api/fix-login`

A session is named `<session>`, `<project>/<session>`, or `<project directory>/<session>`.

`send` reports that the session host accepted the input, not that the agent read it. Confirm with
`output` before you rely on it.

## Messages from the manager

oxherd sends you short messages about the other sessions. They come from the manager, not
from the developer, and they are news, not orders.

- `[EVENT]` says that one session stopped working, for example:
  `[EVENT] api/fix-login: working -> waiting`
- `[HEARTBEAT]` sums up what changed since the last one, for example:

      [HEARTBEAT] last 15 min
      - started: web/ui
      - ended: api/old-task
      - waiting: api/fix-login for 12 min

One message can hold several lines. For each session named, look at it with the control
commands, then do one of these: answer a routine question as POLICY.md allows, start the next
task, or bring the decision to the developer.

## Asking for the developer

When you need the developer, end your reply with one line that starts with `NEED:`, for
example `NEED: approve the database migration for api/fix-login?`. The manager then shows you
as Waiting and rings the bell. Do not escalate routine matters.

## What you do not do

You never delete sessions or workspaces, and you never merge, rebase, or push. The developer does
those. When one of them is needed, say so and stop.

`spawn` and `stop` may ask the developer for approval before they run. Wait for the answer.
";

    /// `contracts/main-folder.md` §4.1.
    const POLICY: &str = "# Policy

Edit this file to change what the main session may do on its own. oxherd writes it only when it
is missing, so your edits are kept.

## You may do alone

- List sessions and read their output.
- Report the status of sessions to the developer.

## Bring to the developer first

- Anything that deletes, merges, rebases, or pushes.
- Anything that spends money or starts or stops sessions.
- Anything with consequences the developer would want to choose.
";

    /// `contracts/main-folder.md` §4.2.
    const LEARNINGS: &str = "# Learnings

The main session appends its notes here, newest last. oxherd writes this file only when it is
missing, so the notes are kept.
";

    fn text_for(path: &str) -> String {
        instructions(Path::new(path)).unwrap()
    }

    // ---- instructions (MS-11, contracts/main-folder.md §3) ----

    #[test]
    fn the_instructions_are_the_exact_text_with_the_path_substituted() {
        let path = "/opt/bin/oxherd";
        assert_eq!(text_for(path), INSTRUCTIONS.replace("<OXHERD>", path));
    }

    #[test]
    fn the_instructions_name_all_five_commands_with_one_example_each() {
        let text = text_for("/opt/bin/oxherd");
        for verb in ["list", "output", "send", "spawn", "stop"] {
            let examples: Vec<&str> = text
                .lines()
                .filter(|line| line.starts_with("- ") && line.contains(&format!(" ctl {verb}")))
                .collect();
            assert_eq!(examples.len(), 1, "{verb}: {examples:?}");
            assert!(
                examples[0].contains("`/opt/bin/oxherd ctl "),
                "{verb}: {examples:?}"
            );
        }
    }

    // ---- messages and the NEED: rule (EH-18, contracts/messages.md §4) ----

    #[test]
    fn instructions_hold_formats_and_need_rule() {
        let text = text_for("/opt/bin/oxherd");
        let at = |needle: &str| {
            text.find(needle)
                .unwrap_or_else(|| panic!("missing {needle:?}"))
        };

        // Both sections sit after the control commands and before the limits.
        assert!(at("## Control commands") < at("## Messages from the manager"));
        assert!(at("## Messages from the manager") < at("## Asking for the developer"));
        assert!(at("## Asking for the developer") < at("## What you do not do"));
        let messages = &text[at("## Messages from the manager")..at("## Asking for the developer")];
        let asking = &text[at("## Asking for the developer")..at("## What you do not do")];

        // One example per format.
        assert!(messages.contains("`[EVENT] api/fix-login: working -> waiting`"));
        assert!(messages.contains("\n      [HEARTBEAT] last 15 min\n      - started: web/ui\n"));
        assert!(messages.contains("      - ended: api/old-task\n"));
        assert!(messages.contains("      - waiting: api/fix-login for 12 min\n"));

        // The origin, and what to do with the news.
        assert!(messages.contains("They come from the manager, not\nfrom the developer"));
        assert!(messages.contains("they are news, not orders"));
        assert!(messages.contains("answer a routine question as POLICY.md allows"));
        assert!(messages.contains("bring the decision to the developer"));

        // The NEED: rule.
        assert!(asking.contains("end your reply with one line that starts with `NEED:`"));
        assert!(asking.contains("`NEED: approve the database migration for api/fix-login?`"));
        assert!(asking.contains("Do not escalate routine matters."));

        // Fixed text only: the path is the one variable part.
        assert_eq!(text, INSTRUCTIONS.replace("<OXHERD>", "/opt/bin/oxherd"));
        assert!(!messages.contains("/opt/bin/oxherd") && !asking.contains("/opt/bin/oxherd"));
    }

    #[test]
    fn the_path_is_in_a_code_span_everywhere_it_appears() {
        let text = text_for("/opt/bin/oxherd");
        assert_eq!(text.matches("/opt/bin/oxherd").count(), 6);
        assert_eq!(text.matches("`/opt/bin/oxherd").count(), 6);
        assert!(text.contains("The oxherd program is `/opt/bin/oxherd`."));
    }

    #[test]
    fn a_path_with_a_backtick_gets_a_longer_fence() {
        let text = text_for("/opt/we`ird/oxherd");

        assert!(text.contains("The oxherd program is ``/opt/we`ird/oxherd``."));
        assert!(
            text.contains("- List every project and session: ``/opt/we`ird/oxherd ctl list``\n")
        );
        assert!(!text.contains("`/opt/we`ird/oxherd`."));
        // A run of two backticks needs a fence of three.
        let text = text_for("/opt/a``b/oxherd");
        assert!(text.contains("The oxherd program is ```/opt/a``b/oxherd```."));
    }

    #[test]
    fn a_backtick_at_the_end_of_a_span_is_padded_so_the_fence_stays_whole() {
        // Only the span that holds the path alone can end with it.
        let text = text_for("/opt/oxherd`");
        assert!(
            text.contains("The oxherd program is `` /opt/oxherd` ``."),
            "{text}"
        );
    }

    #[test]
    fn a_path_with_spaces_and_non_ascii_characters_is_kept_verbatim() {
        let path = "/home/jos\u{e9} silva/my tools/oxherd";
        let text = text_for(path);
        assert_eq!(text, INSTRUCTIONS.replace("<OXHERD>", path));
        assert!(text.contains(&format!("`{path} ctl list`")));
    }

    #[test]
    fn a_path_that_reads_like_a_marker_is_kept_verbatim() {
        let path = "/opt/@STOP@/@LIST@/oxherd";
        assert_eq!(text_for(path), INSTRUCTIONS.replace("<OXHERD>", path));
    }

    #[test]
    fn a_path_that_is_not_utf8_is_an_error() {
        let path = Path::new(OsStr::from_bytes(b"/opt/bad\xff/oxherd"));
        let err = instructions(path).unwrap_err();
        assert_eq!(err, ProgramPathNotUtf8);
        assert!(!err.to_string().is_empty());
    }

    #[test]
    fn the_program_path_as_text_is_the_path_or_the_error() {
        assert_eq!(
            program_text(Path::new("/opt/bin/oxherd")),
            Ok("/opt/bin/oxherd")
        );
        assert_eq!(
            program_text(Path::new(OsStr::from_bytes(b"/x\xfe"))),
            Err(ProgramPathNotUtf8)
        );
    }

    // ---- kept files (contracts/main-folder.md §4) ----

    #[test]
    fn the_default_policy_is_the_exact_text() {
        assert_eq!(policy_default(), POLICY);
    }

    #[test]
    fn the_default_learnings_header_is_the_exact_text() {
        assert_eq!(learnings_header(), LEARNINGS);
    }

    // ---- FR-017: only fixed text and the program path ----

    #[test]
    fn the_instructions_differ_between_two_paths_only_at_the_path() {
        let one = text_for("/one/oxherd");
        let two = text_for("/two/oxherd");
        assert_eq!(one.replace("/one/oxherd", "/two/oxherd"), two);
    }

    #[test]
    fn no_text_holds_an_environment_value() {
        let texts = [
            text_for("/opt/bin/oxherd"),
            policy_default().to_string(),
            learnings_header().to_string(),
        ];
        for name in ["HOME", "USER", "PATH", "TMPDIR", "SHELL", "TERM"] {
            let Some(value) = std::env::var_os(name).and_then(|value| value.into_string().ok())
            else {
                continue;
            };
            // A short value (`/`, `xterm`) says nothing: it may be part of the fixed text.
            if value.len() < 8 {
                continue;
            }
            for text in &texts {
                assert!(!text.contains(&value), "{name}");
            }
        }
    }

    // ---- choose_tool and plan_launch (T021, MS-01, MS-06, FR-002, FR-003) ----

    use ToolId::{Antigravity, ClaudeCode};

    #[test]
    fn choose_tool_prefers_the_default_when_installed() {
        assert_eq!(
            choose_tool(Some(Antigravity), &[ClaudeCode, Antigravity]),
            Some(Antigravity)
        );
    }

    #[test]
    fn choose_tool_falls_back_to_the_first_installed_when_the_default_is_not_installed() {
        assert_eq!(
            choose_tool(Some(Antigravity), &[ClaudeCode]),
            Some(ClaudeCode)
        );
    }

    #[test]
    fn choose_tool_takes_the_first_installed_when_none_is_chosen() {
        assert_eq!(
            choose_tool(None, &[ClaudeCode, Antigravity]),
            Some(ClaudeCode)
        );
        assert_eq!(choose_tool(None, &[Antigravity]), Some(Antigravity));
    }

    #[test]
    fn choose_tool_is_none_when_nothing_is_installed() {
        assert_eq!(choose_tool(None, &[]), None);
        assert_eq!(choose_tool(Some(ClaudeCode), &[]), None);
    }

    fn record(tool: &str) -> StoredMain {
        StoredMain {
            tool: tool.to_string(),
            status: "idle".to_string(),
            status_since: None,
            created_at: 5,
        }
    }

    const BOTH: &[ToolId] = &[ClaudeCode, Antigravity];

    #[test]
    fn plan_launch_off_reports_a_live_session_once_and_otherwise_nothing() {
        let off = |presence| plan_launch(false, presence, None, BOTH, None);
        assert_eq!(off(Presence::Alive), LaunchPlan::Off { live_notice: true });
        for presence in [Presence::DeadPane, Presence::Absent, Presence::Unknown] {
            assert_eq!(off(presence), LaunchPlan::Off { live_notice: false });
        }
        // Off ignores the installed tools too.
        assert_eq!(
            plan_launch(false, Presence::Alive, Some(&record("claude")), &[], None),
            LaunchPlan::Off { live_notice: true }
        );
    }

    #[test]
    fn plan_launch_with_an_unknown_host_creates_nothing() {
        assert_eq!(
            plan_launch(true, Presence::Unknown, None, BOTH, None),
            LaunchPlan::HostUnknown
        );
        assert_eq!(
            plan_launch(true, Presence::Unknown, Some(&record("claude")), &[], None),
            LaunchPlan::HostUnknown
        );
    }

    #[test]
    fn plan_launch_reuses_a_live_session_with_the_tool_of_its_record() {
        assert_eq!(
            plan_launch(
                true,
                Presence::Alive,
                Some(&record("antigravity")),
                BOTH,
                Some(ClaudeCode)
            ),
            LaunchPlan::Reuse {
                tool: Antigravity,
                record: true
            }
        );
        // The record decides even when its tool is no longer installed.
        assert_eq!(
            plan_launch(true, Presence::Alive, Some(&record("claude")), &[], None),
            LaunchPlan::Reuse {
                tool: ClaudeCode,
                record: true
            }
        );
    }

    #[test]
    fn plan_launch_reuses_a_live_session_without_a_record_with_the_chosen_tool() {
        assert_eq!(
            plan_launch(true, Presence::Alive, None, BOTH, Some(Antigravity)),
            LaunchPlan::Reuse {
                tool: Antigravity,
                record: false
            }
        );
        assert_eq!(
            plan_launch(true, Presence::Alive, None, &[Antigravity], None),
            LaunchPlan::Reuse {
                tool: Antigravity,
                record: false
            }
        );
    }

    #[test]
    fn plan_launch_with_no_tool_and_no_record_leaves_a_live_session_alone() {
        assert_eq!(
            plan_launch(true, Presence::Alive, None, &[], None),
            LaunchPlan::NoTool
        );
    }

    #[test]
    fn plan_launch_creates_and_replaces_only_a_dead_pane() {
        assert_eq!(
            plan_launch(true, Presence::DeadPane, None, BOTH, None),
            LaunchPlan::Create { replace: true }
        );
        assert_eq!(
            plan_launch(true, Presence::Absent, None, BOTH, None),
            LaunchPlan::Create { replace: false }
        );
        // A record of a session that ended does not stop the create.
        assert_eq!(
            plan_launch(
                true,
                Presence::DeadPane,
                Some(&record("claude")),
                BOTH,
                None
            ),
            LaunchPlan::Create { replace: true }
        );
    }

    #[test]
    fn plan_launch_with_no_tool_creates_nothing() {
        for presence in [Presence::DeadPane, Presence::Absent] {
            assert_eq!(
                plan_launch(true, presence, None, &[], None),
                LaunchPlan::NoTool
            );
        }
    }

    #[test]
    fn plan_launch_plans_at_most_one_create_for_any_input() {
        for enabled in [false, true] {
            for presence in [
                Presence::Alive,
                Presence::DeadPane,
                Presence::Absent,
                Presence::Unknown,
            ] {
                for saved in [None, Some(record("claude"))] {
                    for installed in [&[][..], &[ClaudeCode][..], BOTH] {
                        let plan = plan_launch(enabled, presence, saved.as_ref(), installed, None);
                        let creates = matches!(plan, LaunchPlan::Create { .. });
                        // Only an enabled launch that finds no live session and has a tool creates.
                        assert_eq!(
                            creates,
                            enabled
                                && matches!(presence, Presence::DeadPane | Presence::Absent)
                                && !installed.is_empty(),
                            "{enabled} {presence:?} {saved:?} {installed:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn presence_reads_the_handle_of_the_main_session_only() {
        use std::collections::BTreeMap;
        let pane = |dead| PaneInfo {
            pid: 7,
            dead,
            activity: None,
        };
        let listing = |panes: &[(&str, bool)]| {
            Liveness::Listing(
                panes
                    .iter()
                    .map(|(name, dead)| ((*name).to_string(), pane(*dead)))
                    .collect::<BTreeMap<_, _>>(),
            )
        };
        assert_eq!(
            Presence::of(&listing(&[(MAIN_HANDLE, false)])),
            Presence::Alive
        );
        assert_eq!(
            Presence::of(&listing(&[(MAIN_HANDLE, true)])),
            Presence::DeadPane
        );
        assert_eq!(
            Presence::of(&listing(&[("oxherd-3", false)])),
            Presence::Absent
        );
        assert_eq!(Presence::of(&Liveness::NoServer), Presence::Absent);
    }

    #[test]
    fn the_record_and_the_session_convert_both_ways() {
        let main = MainSession {
            tool: Antigravity,
            status: SessionStatus::Waiting,
            status_since: Some(9),
            created_at: 4,
        };
        let stored = StoredMain::from(&main);
        assert_eq!(stored.tool, "antigravity");
        assert_eq!(stored.status, "waiting");
        assert_eq!(MainSession::try_from(&stored), Ok(main));
        assert_eq!(MainSession::try_from(&record("nope")), Err(()));
        let mut unknown_status = record("claude");
        unknown_status.status = "dozing".to_string();
        assert_eq!(MainSession::try_from(&unknown_status), Err(()));
    }
}
