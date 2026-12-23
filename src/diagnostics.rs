//! The diagnostics report: what the manager found about the agent tools, the session host, the
//! terminal, and its own files (spec 015). Every value is a closed type, never raw output, so no
//! credential, environment value, or tool text can reach the view.

use std::path::PathBuf;

use crate::activity;
use crate::adapters::ToolLookup;
use crate::error::HostUnavailableReason;
use crate::session_host::{FailureCause, HostProbe, Liveness, SessionGateway, SessionHostStatus};
use crate::status;
use crate::store::StateLocation;

/// Whether the terminal supports color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorSupport {
    Available,
    Unavailable,
    /// The manager does not ask, and draws with its fixed 256-color palette.
    NotChecked,
}

impl ColorSupport {
    pub fn text(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Unavailable => "unavailable",
            Self::NotChecked => "not checked (oxherd draws with 256 colors)",
        }
    }
}

/// Whether the manager asked the terminal to report the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseReporting {
    On,
    Off,
}

impl MouseReporting {
    pub fn text(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off (keyboard only)",
        }
    }
}

/// What the terminal said about its background.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeSignal {
    Light,
    Dark,
    None,
}

impl ThemeSignal {
    pub fn text(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::None => "none (using dark)",
        }
    }
}

/// What the manager knows about the terminal. Every field is always present, so no line of the
/// report can be left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalFacts {
    pub color: ColorSupport,
    pub mouse: MouseReporting,
    pub theme: ThemeSignal,
}

/// The terminal facts of the shipped manager: it does not check color support, and it reports the
/// mouse and theme facts the caller read from the settings and the terminal (FR-007).
pub fn shipped_terminal_facts(mouse: MouseReporting, theme: ThemeSignal) -> TerminalFacts {
    TerminalFacts {
        color: ColorSupport::NotChecked,
        mouse,
        theme,
    }
}

/// Why a fact could not be read. A closed set: no probe or OS text is kept (FR-016).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnknownReason {
    NotFoundOnPath,
    TimedOut,
    CouldNotRun,
    ExitedWithCode(i32),
    ExitedAbnormally,
}

impl UnknownReason {
    /// The reason alone, as in `timed out`.
    pub fn text(self) -> String {
        match self {
            Self::NotFoundOnPath => "not found on PATH".to_string(),
            Self::TimedOut => "timed out".to_string(),
            Self::CouldNotRun => "could not be run".to_string(),
            Self::ExitedWithCode(code) => format!("exited with code {code}"),
            Self::ExitedAbnormally => "exited abnormally".to_string(),
        }
    }

    /// A fact that could not be read, as in `unknown (timed out)` (FR-015).
    pub fn fact(self) -> String {
        format!("unknown ({})", self.text())
    }
}

impl From<HostUnavailableReason> for UnknownReason {
    fn from(reason: HostUnavailableReason) -> Self {
        match reason {
            HostUnavailableReason::NotFound => Self::NotFoundOnPath,
            HostUnavailableReason::SpawnFailed => Self::CouldNotRun,
            HostUnavailableReason::NonZeroExit(Some(code)) => Self::ExitedWithCode(code),
            HostUnavailableReason::NonZeroExit(None) => Self::ExitedAbnormally,
            HostUnavailableReason::TimedOut => Self::TimedOut,
        }
    }
}

impl From<FailureCause> for UnknownReason {
    fn from(cause: FailureCause) -> Self {
        match cause {
            FailureCause::SpawnFailed => Self::CouldNotRun,
            FailureCause::TimedOut => Self::TimedOut,
            FailureCause::Exited(Some(code)) => Self::ExitedWithCode(code),
            FailureCause::Exited(None) => Self::ExitedAbnormally,
            // The command ran and exited 0, but its answer could not be read (A-P2).
            FailureCause::Unreadable => Self::ExitedWithCode(0),
        }
    }
}

/// Whether a tool executable was found on `PATH`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolState {
    /// The regular file the user can execute that the lookup found.
    Installed(PathBuf),
    /// Nothing runnable found; `command` is what was looked for. A file without execute
    /// permission counts as missing.
    Missing { command: &'static str },
}

/// How much of a session's status the manager can detect for a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectionMode {
    Full,
    /// No Waiting or Idle.
    Reduced,
}

/// One supported agent tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolEntry {
    pub display_name: &'static str,
    pub presence: ToolState,
    /// Set for a missing tool too.
    pub detection: DetectionMode,
}

/// Every tool the lookup searches for, in its order, with whether it was found now and how much
/// of its status the manager can detect. The lookup only searches `PATH`; it never runs a tool.
pub fn gather_tools(tools: &ToolLookup) -> Vec<ToolEntry> {
    tools
        .tools()
        .iter()
        .zip(tools.lookup())
        .map(|(tool, presence)| ToolEntry {
            display_name: tool.display_name(),
            presence: match presence.found {
                Some(path) => ToolState::Installed(path),
                None => ToolState::Missing {
                    command: tool.command(),
                },
            },
            detection: if status::reduced_status(*tool) {
                DetectionMode::Reduced
            } else {
                DetectionMode::Full
            },
        })
        .collect()
}

/// The tool lines of the report: a state line and a detection line per tool.
pub fn tool_lines(tools: &[ToolEntry]) -> Vec<String> {
    tools
        .iter()
        .flat_map(|tool| {
            let state = match &tool.presence {
                ToolState::Installed(path) => format!("installed at {}", path.display()),
                ToolState::Missing { command } => format!("missing ({command} not found on PATH)"),
            };
            let detection = match tool.detection {
                DetectionMode::Full => "full",
                DetectionMode::Reduced => "reduced (no Waiting or Idle)",
            };
            [
                format!("  {}: {state}", tool.display_name),
                format!("    status detection: {detection}"),
            ]
        })
        .collect()
}

/// Whether the session host can be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostAvailability {
    Available(PathBuf),
    /// The probe detail is dropped and never kept.
    Unavailable(UnknownReason),
}

/// How many sessions the private socket holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCount {
    Sessions(usize),
    NoServer,
    Unknown(UnknownReason),
}

/// The session host: whether it works and what the private socket holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostEntry {
    pub availability: HostAvailability,
    pub count: SessionCount,
}

/// The session host: asks the probe once, and only when the host is usable lists the private
/// socket once. An unusable host gives an unknown count with the probe's reason, never zero
/// (FR-004, FR-005). No other host call is made and nothing is written (FR-013).
pub fn gather_host(probe: &dyn HostProbe, host: &dyn SessionGateway) -> HostEntry {
    match probe.probe() {
        SessionHostStatus::Available { program, .. } => HostEntry {
            availability: HostAvailability::Available(program),
            count: match host.liveness() {
                Liveness::Listing(panes) => SessionCount::Sessions(panes.len()),
                Liveness::NoServer => SessionCount::NoServer,
                Liveness::Unknown(_, cause) => SessionCount::Unknown(UnknownReason::from(cause)),
            },
        },
        SessionHostStatus::Unavailable { reason, .. } => {
            let reason = UnknownReason::from(reason);
            HostEntry {
                availability: HostAvailability::Unavailable(reason),
                count: SessionCount::Unknown(reason),
            }
        }
    }
}

/// The host lines of the report: an availability line and a sessions line.
pub fn host_lines(host: &HostEntry) -> Vec<String> {
    let availability = match &host.availability {
        HostAvailability::Available(program) => format!("available at {}", program.display()),
        HostAvailability::Unavailable(reason) => format!("unavailable ({})", reason.text()),
    };
    let sessions = match host.count {
        SessionCount::Sessions(count) => count.to_string(),
        SessionCount::NoServer => "0 (no server running)".to_string(),
        SessionCount::Unknown(reason) => reason.fact(),
    };
    vec![
        format!("  availability: {availability}"),
        format!("  sessions: {sessions}"),
    ]
}

/// Where the manager keeps its files. None is checked on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileLocations {
    pub state: PathBuf,
    pub activity_log: PathBuf,
    pub worktrees: PathBuf,
}

/// The terminal lines of the report: one per fact, none left out (FR-009).
pub fn terminal_lines(facts: &TerminalFacts) -> Vec<String> {
    vec![
        format!("  color: {}", facts.color.text()),
        format!("  mouse reporting: {}", facts.mouse.text()),
        format!("  theme signal: {}", facts.theme.text()),
    ]
}

/// The three paths, built from the same location the store and the log use. None is opened,
/// created, or checked (FR-010).
pub fn file_locations(location: &StateLocation) -> FileLocations {
    FileLocations {
        state: location.state_file.clone(),
        activity_log: activity::file::log_path(&location.dir),
        worktrees: location.worktrees.clone(),
    }
}

/// The file lines of the report: the saved state, the activity log, then the worktrees folder.
pub fn file_lines(files: &FileLocations) -> Vec<String> {
    vec![
        format!("  saved state: {}", files.state.display()),
        format!("  activity log: {}", files.activity_log.display()),
        format!("  worktrees: {}", files.worktrees.display()),
    ]
}

/// A point-in-time snapshot, built once when the view opens and never saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticsReport {
    pub tools: Vec<ToolEntry>,
    pub host: HostEntry,
    pub terminal: TerminalFacts,
    pub files: FileLocations,
}

impl DiagnosticsReport {
    /// The report as plain lines, before wrapping, in the layout of contracts/diagnostics-view.md
    /// §2: a title, then the four sections separated by an empty line.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec!["Diagnostics".to_string(), String::new()];
        lines.push("Agent tools".to_string());
        lines.extend(tool_lines(&self.tools));
        lines.push(String::new());
        lines.push("Session host".to_string());
        lines.extend(host_lines(&self.host));
        lines.push(String::new());
        lines.push("Terminal".to_string());
        lines.extend(terminal_lines(&self.terminal));
        lines.push(String::new());
        lines.push("Files".to_string());
        lines.extend(file_lines(&self.files));
        lines
    }
}

/// Gathers every fact once: the tool lookup, then the probe, then (only for a usable host) the
/// listing. Nothing is written, and no environment, screen, or file content is read (FR-013,
/// FR-014).
pub fn gather(
    tools: &ToolLookup,
    probe: &dyn HostProbe,
    host: &dyn SessionGateway,
    terminal: TerminalFacts,
    location: &StateLocation,
) -> DiagnosticsReport {
    DiagnosticsReport {
        tools: gather_tools(tools),
        host: gather_host(probe, host),
        terminal,
        files: file_locations(location),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_reason_text_covers_the_five_variants() {
        let cases = [
            (UnknownReason::NotFoundOnPath, "not found on PATH"),
            (UnknownReason::TimedOut, "timed out"),
            (UnknownReason::CouldNotRun, "could not be run"),
            (UnknownReason::ExitedWithCode(3), "exited with code 3"),
            (UnknownReason::ExitedAbnormally, "exited abnormally"),
        ];
        for (reason, text) in cases {
            assert_eq!(reason.text(), text);
            assert_eq!(reason.fact(), format!("unknown ({text})"));
        }
    }

    #[test]
    fn unknown_reason_text_from_a_host_unavailable_reason() {
        let cases = [
            (
                HostUnavailableReason::NotFound,
                UnknownReason::NotFoundOnPath,
            ),
            (HostUnavailableReason::TimedOut, UnknownReason::TimedOut),
            (
                HostUnavailableReason::SpawnFailed,
                UnknownReason::CouldNotRun,
            ),
            (
                HostUnavailableReason::NonZeroExit(Some(2)),
                UnknownReason::ExitedWithCode(2),
            ),
            (
                HostUnavailableReason::NonZeroExit(None),
                UnknownReason::ExitedAbnormally,
            ),
        ];
        for (reason, expected) in cases {
            assert_eq!(UnknownReason::from(reason), expected);
        }
    }

    #[test]
    fn unknown_reason_text_from_a_failure_cause() {
        let cases = [
            (FailureCause::SpawnFailed, UnknownReason::CouldNotRun),
            (FailureCause::TimedOut, UnknownReason::TimedOut),
            (
                FailureCause::Exited(Some(1)),
                UnknownReason::ExitedWithCode(1),
            ),
            (FailureCause::Exited(None), UnknownReason::ExitedAbnormally),
            // An unreadable answer of a command that exited 0 reads as code 0 (A-P2).
            (FailureCause::Unreadable, UnknownReason::ExitedWithCode(0)),
        ];
        for (cause, expected) in cases {
            assert_eq!(UnknownReason::from(cause), expected);
        }
    }

    #[test]
    fn terminal_fact_texts_are_fixed() {
        assert_eq!(ColorSupport::Available.text(), "available");
        assert_eq!(ColorSupport::Unavailable.text(), "unavailable");
        assert_eq!(
            ColorSupport::NotChecked.text(),
            "not checked (oxherd draws with 256 colors)"
        );
        assert_eq!(MouseReporting::On.text(), "on");
        assert_eq!(MouseReporting::Off.text(), "off (keyboard only)");
        assert_eq!(ThemeSignal::Light.text(), "light");
        assert_eq!(ThemeSignal::Dark.text(), "dark");
        assert_eq!(ThemeSignal::None.text(), "none (using dark)");
    }

    #[test]
    fn shipped_terminal_facts_report_the_given_mouse_and_theme() {
        for mouse in [MouseReporting::On, MouseReporting::Off] {
            for theme in [ThemeSignal::Light, ThemeSignal::Dark, ThemeSignal::None] {
                assert_eq!(
                    shipped_terminal_facts(mouse, theme),
                    TerminalFacts {
                        color: ColorSupport::NotChecked,
                        mouse,
                        theme,
                    }
                );
            }
        }
    }

    // ---- tools (US1) ----

    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use crate::adapters::antigravity::{Antigravity, StatusMode};
    use crate::adapters::claude_code::ClaudeCode;
    use crate::adapters::{AgentTool, SESSION_TOOLS, ToolLookup};

    static REDUCED_ANTIGRAVITY: Antigravity = Antigravity::new(StatusMode::Reduced);
    const REDUCED_TOOLS: &[&dyn AgentTool] = &[&ClaudeCode, &REDUCED_ANTIGRAVITY];

    fn install(dir: &Path, name: &str, mode: u32) {
        let path = dir.join(name);
        fs::write(&path, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn lookup(tools: &'static [&'static dyn AgentTool], dir: &Path) -> ToolLookup {
        ToolLookup::new(tools, Some(dir.as_os_str().to_owned()))
    }

    /// The four presence combinations of `claude` and `agy`: `(claude, agy)` installed.
    const COMBINATIONS: [(bool, bool); 4] =
        [(false, false), (true, false), (false, true), (true, true)];

    fn dir_with(claude: bool, agy: bool) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        if claude {
            install(dir.path(), "claude", 0o755);
        }
        if agy {
            install(dir.path(), "agy", 0o755);
        }
        dir
    }

    fn presence_of(entries: &[ToolEntry]) -> Vec<bool> {
        entries
            .iter()
            .map(|entry| matches!(entry.presence, ToolState::Installed(_)))
            .collect()
    }

    #[test]
    fn gather_tools_reports_each_presence_combination() {
        for (claude, agy) in COMBINATIONS {
            let dir = dir_with(claude, agy);
            let entries = gather_tools(&lookup(SESSION_TOOLS, dir.path()));
            let names: Vec<_> = entries.iter().map(|entry| entry.display_name).collect();
            assert_eq!(names, ["Claude Code", "Antigravity"]);
            assert_eq!(presence_of(&entries), [claude, agy], "{claude} {agy}");
        }
    }

    #[test]
    fn gather_tools_installed_carries_the_found_path_and_missing_the_command() {
        let dir = dir_with(true, false);
        let entries = gather_tools(&lookup(SESSION_TOOLS, dir.path()));
        assert_eq!(
            entries[0].presence,
            ToolState::Installed(dir.path().join("claude"))
        );
        assert_eq!(entries[1].presence, ToolState::Missing { command: "agy" });
    }

    #[test]
    fn gather_tools_treats_a_file_without_execute_permission_as_missing() {
        let dir = tempfile::tempdir().unwrap();
        install(dir.path(), "claude", 0o644);
        let entries = gather_tools(&lookup(SESSION_TOOLS, dir.path()));
        assert_eq!(
            entries[0].presence,
            ToolState::Missing { command: "claude" }
        );
    }

    #[test]
    fn gather_tools_with_no_path_finds_nothing() {
        let entries = gather_tools(&ToolLookup::new(SESSION_TOOLS, None));
        assert_eq!(presence_of(&entries), [false, false]);
    }

    #[test]
    fn gather_detection_mode_follows_the_adapter_for_every_combination() {
        for (claude, agy) in COMBINATIONS {
            let dir = dir_with(claude, agy);
            let shipped = gather_tools(&lookup(SESSION_TOOLS, dir.path()));
            let reduced = gather_tools(&lookup(REDUCED_TOOLS, dir.path()));
            let modes = |entries: &[ToolEntry]| -> Vec<DetectionMode> {
                entries.iter().map(|entry| entry.detection).collect()
            };
            // A missing tool still has a mode (US1 scenario 4).
            assert_eq!(
                modes(&shipped),
                [DetectionMode::Full, DetectionMode::Full],
                "{claude} {agy}"
            );
            assert_eq!(
                modes(&reduced),
                [DetectionMode::Full, DetectionMode::Reduced],
                "{claude} {agy}"
            );
        }
    }

    #[test]
    fn tool_lines_for_an_installed_and_a_missing_tool() {
        let entries = vec![
            ToolEntry {
                display_name: "Claude Code",
                presence: ToolState::Installed(PathBuf::from("/home/dev/.local/bin/claude")),
                detection: DetectionMode::Full,
            },
            ToolEntry {
                display_name: "Antigravity",
                presence: ToolState::Missing { command: "agy" },
                detection: DetectionMode::Reduced,
            },
        ];
        assert_eq!(
            tool_lines(&entries),
            [
                "  Claude Code: installed at /home/dev/.local/bin/claude",
                "    status detection: full",
                "  Antigravity: missing (agy not found on PATH)",
                "    status detection: reduced (no Waiting or Idle)",
            ]
        );
    }

    #[test]
    fn tool_lines_follow_the_lookup_order() {
        let dir = dir_with(false, true);
        let lines = tool_lines(&gather_tools(&lookup(SESSION_TOOLS, dir.path())));
        assert_eq!(
            lines,
            [
                "  Claude Code: missing (claude not found on PATH)".to_string(),
                "    status detection: full".to_string(),
                format!(
                    "  Antigravity: installed at {}",
                    dir.path().join("agy").display()
                ),
                "    status detection: full".to_string(),
            ]
        );
    }

    #[test]
    fn tool_lines_of_no_tools_is_empty() {
        assert!(tool_lines(&[]).is_empty());
    }

    // ---- session host (US2) ----

    use std::ffi::OsString;
    use std::rc::Rc;
    use std::time::Duration;

    use crate::process::{RunError, ScriptedForeground, ScriptedRunner};
    use crate::session_host::fake::{
        FixedProbe, HostCall, ScriptedHost, listing, unknown_with_cause,
    };
    use crate::session_host::{
        HostProbe, Liveness, PROGRAM, PathProbe, SessionGateway, SessionHostStatus, TmuxGateway,
    };

    const REASONS: [(HostUnavailableReason, UnknownReason); 5] = [
        (
            HostUnavailableReason::NotFound,
            UnknownReason::NotFoundOnPath,
        ),
        (
            HostUnavailableReason::SpawnFailed,
            UnknownReason::CouldNotRun,
        ),
        (
            HostUnavailableReason::NonZeroExit(Some(2)),
            UnknownReason::ExitedWithCode(2),
        ),
        (
            HostUnavailableReason::NonZeroExit(None),
            UnknownReason::ExitedAbnormally,
        ),
        (HostUnavailableReason::TimedOut, UnknownReason::TimedOut),
    ];

    const CAUSES: [(FailureCause, UnknownReason); 5] = [
        (FailureCause::SpawnFailed, UnknownReason::CouldNotRun),
        (FailureCause::TimedOut, UnknownReason::TimedOut),
        (
            FailureCause::Exited(Some(1)),
            UnknownReason::ExitedWithCode(1),
        ),
        (FailureCause::Exited(None), UnknownReason::ExitedAbnormally),
        (FailureCause::Unreadable, UnknownReason::ExitedWithCode(0)),
    ];

    /// A probe whose failure carries probe text, to prove the text is dropped.
    #[derive(Debug)]
    struct DetailedProbe(SessionHostStatus);

    impl HostProbe for DetailedProbe {
        fn probe(&self) -> SessionHostStatus {
            self.0.clone()
        }
    }

    const PROBE_DETAIL: &str = "PROBE-DETAIL-sk-secret";
    const LISTING_DETAIL: &str = "LISTING-DETAIL-sk-secret";

    #[test]
    fn gather_host_available_carries_the_program_and_counts_the_sessions() {
        let probe = FixedProbe::available("/usr/bin/tmux");
        let host = ScriptedHost::new();
        host.script_liveness([listing(&[(1, 10, false), (2, 11, true), (3, 12, false)])]);
        assert_eq!(
            gather_host(&probe, &host),
            HostEntry {
                availability: HostAvailability::Available(PathBuf::from("/usr/bin/tmux")),
                count: SessionCount::Sessions(3),
            }
        );
        assert_eq!(probe.calls(), 1);
        assert_eq!(host.calls(), [HostCall::Liveness]);
    }

    #[test]
    fn gather_host_unavailable_maps_every_reason_and_drops_the_detail() {
        for (reason, expected) in REASONS {
            let probe = DetailedProbe(SessionHostStatus::Unavailable {
                reason,
                detail: PROBE_DETAIL.to_string(),
            });
            let entry = gather_host(&probe, &ScriptedHost::new());
            assert_eq!(
                entry,
                HostEntry {
                    availability: HostAvailability::Unavailable(expected),
                    count: SessionCount::Unknown(expected),
                },
                "{expected:?}"
            );
            assert!(!format!("{entry:?}").contains(PROBE_DETAIL), "{expected:?}");
        }
    }

    #[test]
    fn gather_host_unavailable_makes_no_liveness_call() {
        for (reason, expected) in REASONS {
            let probe = FixedProbe::unavailable(reason);
            let host = ScriptedHost::new();
            host.script_liveness([listing(&[(1, 10, false)])]);
            let entry = gather_host(&probe, &host);
            // An unavailable host never reads as zero sessions (US2 scenario 3).
            assert!(
                matches!(entry.count, SessionCount::Unknown(_)),
                "{expected:?}: {entry:?}"
            );
            assert_eq!(probe.calls(), 1);
            assert_eq!(host.calls(), [], "{expected:?}");
        }
    }

    #[test]
    fn gather_count_of_a_listing_counts_distinct_session_names() {
        let probe = FixedProbe::available("/usr/bin/tmux");
        let host = ScriptedHost::new();
        host.script_liveness([listing(&[(7, 10, false), (7, 11, false), (8, 12, false)])]);
        assert_eq!(gather_host(&probe, &host).count, SessionCount::Sessions(2));
    }

    #[test]
    fn gather_count_of_an_empty_listing_is_zero_sessions() {
        let probe = FixedProbe::available("/usr/bin/tmux");
        let host = ScriptedHost::new();
        host.script_liveness([listing(&[])]);
        assert_eq!(gather_host(&probe, &host).count, SessionCount::Sessions(0));
    }

    #[test]
    fn gather_count_with_no_server_is_no_server() {
        let probe = FixedProbe::available("/usr/bin/tmux");
        let host = ScriptedHost::new();
        host.script_liveness([Liveness::NoServer]);
        assert_eq!(gather_host(&probe, &host).count, SessionCount::NoServer);
    }

    #[test]
    fn gather_count_unknown_maps_every_failure_cause_and_drops_the_detail() {
        for (cause, expected) in CAUSES {
            let probe = FixedProbe::available("/usr/bin/tmux");
            let host = ScriptedHost::new();
            host.script_liveness([unknown_with_cause(LISTING_DETAIL, cause)]);
            let entry = gather_host(&probe, &host);
            assert_eq!(entry.count, SessionCount::Unknown(expected), "{cause:?}");
            assert!(!format!("{entry:?}").contains(LISTING_DETAIL), "{cause:?}");
        }
    }

    #[test]
    fn one_failed_fact_leaves_the_rest() {
        let probe = FixedProbe::available("/usr/bin/tmux");
        let host = ScriptedHost::new();
        host.script_liveness([unknown_with_cause("x", FailureCause::TimedOut)]);
        let entry = gather_host(&probe, &host);
        assert_eq!(
            entry.availability,
            HostAvailability::Available(PathBuf::from("/usr/bin/tmux"))
        );
        assert_eq!(entry.count, SessionCount::Unknown(UnknownReason::TimedOut));
    }

    /// A `PATH` directory holding a `tmux` that the scripted runner never runs for real.
    fn path_with_tmux() -> (tempfile::TempDir, OsString) {
        let dir = tempfile::tempdir().unwrap();
        install(dir.path(), PROGRAM, 0o755);
        let path = dir.path().as_os_str().to_owned();
        (dir, path)
    }

    fn timed_out_runner() -> Rc<ScriptedRunner> {
        Rc::new(ScriptedRunner::new(|| Err(RunError::TimedOut)))
    }

    #[test]
    fn timed_out_probe_and_listing_read_unknown_timed_out() {
        let (_dir, path) = path_with_tmux();
        let probe = PathProbe::new(
            Box::new(timed_out_runner()),
            Some(path.clone()),
            Duration::from_secs(2),
        );
        let gateway = TmuxGateway::new(
            Box::new(timed_out_runner()),
            Box::new(ScriptedForeground::exits(0)),
            PathBuf::from("/usr/bin/tmux"),
            "oxherd".to_string(),
            Vec::new(),
            Duration::from_secs(2),
        );
        // The probe times out: unavailable, and the count is unknown for the same reason.
        assert_eq!(
            gather_host(&probe, &gateway),
            HostEntry {
                availability: HostAvailability::Unavailable(UnknownReason::TimedOut),
                count: SessionCount::Unknown(UnknownReason::TimedOut),
            }
        );
        // The probe answers but the listing times out: available, count unknown.
        let probe = PathProbe::new(
            Box::new(ScriptedRunner::exits(0, "tmux 3.4", "")),
            Some(path.clone()),
            Duration::from_secs(2),
        );
        assert_eq!(
            gather_host(&probe, &gateway),
            HostEntry {
                availability: HostAvailability::Available(PathBuf::from(&path).join(PROGRAM)),
                count: SessionCount::Unknown(UnknownReason::TimedOut),
            }
        );
        assert!(matches!(gateway.liveness(), Liveness::Unknown(_, _)));
    }

    #[test]
    fn host_lines_for_an_available_host() {
        let lines = |count| {
            host_lines(&HostEntry {
                availability: HostAvailability::Available(PathBuf::from("/usr/bin/tmux")),
                count,
            })
        };
        assert_eq!(
            lines(SessionCount::Sessions(3)),
            [
                "  availability: available at /usr/bin/tmux",
                "  sessions: 3"
            ]
        );
        assert_eq!(
            lines(SessionCount::Sessions(0)),
            [
                "  availability: available at /usr/bin/tmux",
                "  sessions: 0"
            ]
        );
        assert_eq!(
            lines(SessionCount::NoServer),
            [
                "  availability: available at /usr/bin/tmux",
                "  sessions: 0 (no server running)"
            ]
        );
        assert_eq!(
            lines(SessionCount::Unknown(UnknownReason::TimedOut)),
            [
                "  availability: available at /usr/bin/tmux",
                "  sessions: unknown (timed out)"
            ]
        );
    }

    #[test]
    fn host_lines_for_an_unavailable_host_show_the_same_reason_twice() {
        for (reason, expected) in REASONS {
            let probe = DetailedProbe(SessionHostStatus::Unavailable {
                reason,
                detail: PROBE_DETAIL.to_string(),
            });
            let lines = host_lines(&gather_host(&probe, &ScriptedHost::new()));
            let text = expected.text();
            assert_eq!(
                lines,
                [
                    format!("  availability: unavailable ({text})"),
                    format!("  sessions: unknown ({text})"),
                ],
                "{expected:?}"
            );
            assert!(!lines.join("\n").contains(PROBE_DETAIL));
        }
    }

    #[test]
    fn host_lines_show_no_detail_text_for_a_failed_listing() {
        let probe = FixedProbe::available("/usr/bin/tmux");
        let host = ScriptedHost::new();
        host.script_liveness([unknown_with_cause(
            LISTING_DETAIL,
            FailureCause::Exited(Some(1)),
        )]);
        let lines = host_lines(&gather_host(&probe, &host));
        assert_eq!(
            lines,
            [
                "  availability: available at /usr/bin/tmux",
                "  sessions: unknown (exited with code 1)"
            ]
        );
    }
    // ---- terminal and files (US3) ----

    use crate::store::StateLocation;

    #[test]
    fn terminal_lines_cover_every_variant_without_omitting_a_line() {
        let colors = [
            (ColorSupport::Available, "available"),
            (ColorSupport::Unavailable, "unavailable"),
            (
                ColorSupport::NotChecked,
                "not checked (oxherd draws with 256 colors)",
            ),
        ];
        let mice = [
            (MouseReporting::On, "on"),
            (MouseReporting::Off, "off (keyboard only)"),
        ];
        let themes = [
            (ThemeSignal::Light, "light"),
            (ThemeSignal::Dark, "dark"),
            (ThemeSignal::None, "none (using dark)"),
        ];
        for (color, color_text) in colors {
            for (mouse, mouse_text) in mice {
                for (theme, theme_text) in themes {
                    assert_eq!(
                        terminal_lines(&TerminalFacts {
                            color,
                            mouse,
                            theme
                        }),
                        [
                            format!("  color: {color_text}"),
                            format!("  mouse reporting: {mouse_text}"),
                            format!("  theme signal: {theme_text}"),
                        ]
                    );
                }
            }
        }
    }

    #[test]
    fn terminal_lines_of_injected_facts_read_available_on_light() {
        let facts = TerminalFacts {
            color: ColorSupport::Available,
            mouse: MouseReporting::On,
            theme: ThemeSignal::Light,
        };
        assert_eq!(
            terminal_lines(&facts),
            [
                "  color: available",
                "  mouse reporting: on",
                "  theme signal: light"
            ]
        );
    }

    #[test]
    fn terminal_lines_of_the_shipped_facts_are_the_three_fixed_lines() {
        assert_eq!(
            terminal_lines(&shipped_terminal_facts(
                MouseReporting::Off,
                ThemeSignal::None
            )),
            [
                "  color: not checked (oxherd draws with 256 colors)",
                "  mouse reporting: off (keyboard only)",
                "  theme signal: none (using dark)"
            ]
        );
    }

    #[test]
    fn file_paths_equal_sink_and_log_paths() {
        let dir = tempfile::tempdir().unwrap();
        let location = StateLocation::new(dir.path().join(".oxherd"));
        let files = file_locations(&location);
        assert_eq!(files.state, location.state_file);
        assert_eq!(
            files.activity_log,
            crate::activity::file::log_path(&location.dir)
        );
        assert_eq!(
            file_lines(&files),
            [
                format!("  saved state: {}", location.state_file.display()),
                format!(
                    "  activity log: {}",
                    crate::activity::file::log_path(&location.dir).display()
                ),
                format!("  worktrees: {}", location.worktrees.display()),
            ]
        );
    }

    #[test]
    fn file_locations_show_state_log_and_worktrees() {
        let dir = tempfile::tempdir().unwrap();
        let location = StateLocation::new(dir.path().join(".oxherd"));
        let lines = file_lines(&file_locations(&location));
        let root = location.root.display();
        assert_eq!(
            lines,
            [
                format!("  saved state: {root}/state/state.json"),
                format!("  activity log: {root}/state/activity.log"),
                format!("  worktrees: {root}/worktrees"),
            ]
        );
        // Shown without checking the folder.
        assert!(!location.worktrees.exists());
    }

    #[test]
    fn file_locations_leave_the_state_directory_empty() {
        let dir = tempfile::tempdir().unwrap();
        let location = StateLocation::new(dir.path().join(".oxherd"));
        let files = file_locations(&location);
        let _ = file_lines(&files);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        assert!(!files.state.exists());
        assert!(!files.activity_log.exists());
    }

    // ---- assembly (US4) ----

    fn gather_with(
        dir: &Path,
        probe: &FixedProbe,
        host: &ScriptedHost,
        facts: TerminalFacts,
    ) -> DiagnosticsReport {
        gather(
            &lookup(SESSION_TOOLS, dir),
            probe,
            host,
            facts,
            &StateLocation::new(dir.join(".oxherd")),
        )
    }

    #[test]
    fn lines_match_the_contract_layout() {
        let dir = dir_with(true, false);
        let host = ScriptedHost::new();
        host.script_liveness([listing(&[(1, 10, false), (2, 11, false)])]);
        let report = gather_with(
            dir.path(),
            &FixedProbe::available("/usr/bin/tmux"),
            &host,
            shipped_terminal_facts(MouseReporting::Off, ThemeSignal::None),
        );
        let location = StateLocation::new(dir.path().join(".oxherd"));
        assert_eq!(
            report.lines(),
            [
                "Diagnostics".to_string(),
                String::new(),
                "Agent tools".to_string(),
                format!(
                    "  Claude Code: installed at {}",
                    dir.path().join("claude").display()
                ),
                "    status detection: full".to_string(),
                "  Antigravity: missing (agy not found on PATH)".to_string(),
                "    status detection: full".to_string(),
                String::new(),
                "Session host".to_string(),
                "  availability: available at /usr/bin/tmux".to_string(),
                "  sessions: 2".to_string(),
                String::new(),
                "Terminal".to_string(),
                "  color: not checked (oxherd draws with 256 colors)".to_string(),
                "  mouse reporting: off (keyboard only)".to_string(),
                "  theme signal: none (using dark)".to_string(),
                String::new(),
                "Files".to_string(),
                format!("  saved state: {}", location.state_file.display()),
                format!(
                    "  activity log: {}",
                    crate::activity::file::log_path(&location.dir).display()
                ),
                format!("  worktrees: {}", location.worktrees.display()),
            ]
        );
    }

    #[test]
    fn gather_calls_in_order_and_only_these() {
        let dir = dir_with(true, true);
        let probe = FixedProbe::available("/usr/bin/tmux");
        let host = ScriptedHost::new();
        let _ = gather_with(
            dir.path(),
            &probe,
            &host,
            shipped_terminal_facts(MouseReporting::Off, ThemeSignal::None),
        );
        assert_eq!(probe.calls(), 1);
        assert_eq!(host.calls(), [HostCall::Liveness]);

        let probe = FixedProbe::unavailable(HostUnavailableReason::NotFound);
        let host = ScriptedHost::new();
        let report = gather_with(
            dir.path(),
            &probe,
            &host,
            shipped_terminal_facts(MouseReporting::Off, ThemeSignal::None),
        );
        assert_eq!(probe.calls(), 1);
        assert!(host.calls().is_empty());
        let lines = report.lines();
        assert!(lines.contains(&"  availability: unavailable (not found on PATH)".to_string()));
        assert!(lines.contains(&"  sessions: unknown (not found on PATH)".to_string()));
    }

    #[test]
    fn gather_never_writes() {
        let dir = dir_with(false, false);
        let state = tempfile::tempdir().unwrap();
        let report = gather(
            &lookup(SESSION_TOOLS, dir.path()),
            &FixedProbe::available("/usr/bin/tmux"),
            &ScriptedHost::new(),
            shipped_terminal_facts(MouseReporting::Off, ThemeSignal::None),
            &StateLocation::new(state.path().join(".oxherd")),
        );
        let _ = report.lines();
        assert_eq!(fs::read_dir(state.path()).unwrap().count(), 0);
    }
}
