#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Saved-state load and create at launch step 5, through `run_launch` in-process with an
//! "interactive" terminal probe and a fixed clock, so every damaged-copy name is known in advance.

mod common;

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use oxherd::clock::{FixedClock, format_utc_timestamp};
use oxherd::error::LaunchError;
use oxherd::launch::{FixedTerminalProbe, LaunchDeps, LaunchEnv, Launched, run_launch};
use oxherd::store::{self, LoadOutcome};
use oxherd::ui::{Dismiss, NoticeKind};
use ratatui::crossterm::event::{Event, KeyCode, KeyModifiers};

use common::{TempEnv, snapshot_dir};

/// 2026-12-14T09:08:07Z.
const FIXED_SECONDS: u64 = 1_797_239_287;
const FIXED_TIMESTAMP: &str = "20261214T090807Z";

struct Fixture {
    _env: TempEnv,
    launch_env: LaunchEnv,
    dir: PathBuf,
}

impl Fixture {
    /// Fake `tmux` and both agent tools on `PATH`; the state directory does not exist yet.
    fn new() -> Self {
        let env = TempEnv::new();
        env.fake_tmux_ok();
        env.fake_tool("claude");
        env.fake_tool("agy");
        let launch_env = LaunchEnv {
            path: Some(env.path_value()),
            home: Some(env.home_value()),
            xdg_state_home: None,
            launch_dir: None,
            agent_env: Vec::new(),
            program: Some(PathBuf::from("/opt/oxherd/bin/oxherd")),
        };
        let dir = env.home().join(".oxherd/state");
        Self {
            _env: env,
            launch_env,
            dir,
        }
    }

    /// Creates the state directory (mode `0700`) so a test can put files in it first.
    fn create_dir(&self) {
        fs::create_dir_all(&self.dir).unwrap();
        fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700)).unwrap();
    }

    /// Makes the fake tmux list the sessions with these ids as running, so a recorded
    /// working session is not found missing at launch.
    fn live(&self, ids: &[u64]) {
        let hosts: Vec<String> = ids.iter().map(|id| format!("oxherd-{id}")).collect();
        let hosts: Vec<&str> = hosts.iter().map(String::as_str).collect();
        self._env.fake_tmux_listing(&hosts);
    }

    fn state_file(&self) -> PathBuf {
        self.dir.join("state.json")
    }

    fn damaged_path(&self, suffix: &str) -> PathBuf {
        self.dir
            .join(format!("state.json.damaged-{FIXED_TIMESTAMP}{suffix}"))
    }

    fn launch(&self) -> Result<Launched, LaunchError> {
        common::serialized(|| run_launch(&self.launch_env, &self.deps()))
    }

    fn deps(&self) -> LaunchDeps {
        LaunchDeps {
            terminal: Box::new(FixedTerminalProbe::INTERACTIVE),
            clock: Box::new(FixedClock(UNIX_EPOCH + Duration::from_secs(FIXED_SECONDS))),
            ..LaunchDeps::default()
        }
    }

    /// Launches and expects success. The instance guard lives as long as the result: drop it
    /// before launching again.
    fn launch_ok(&self) -> Launched {
        self.launch().unwrap()
    }

    fn mode(&self, path: &std::path::Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }
}

/// The version-17 default of specs/026 contracts/settings-and-state.md, byte for byte.
const DEFAULT_TEXT: &str = "{\n  \"version\": 17,\n  \"next_project_id\": 1,\n  \"projects\": [],\n  \"next_session_id\": 1,\n  \"sessions\": [],\n  \"main_session\": null,\n  \"settings\": {\n    \"theme\": \"system\",\n    \"mouse_enabled\": true,\n    \"bell_enabled\": true,\n    \"animation\": true,\n    \"default_tool\": null,\n    \"default_isolation\": true,\n    \"session_limit\": 10,\n    \"main_session\": true,\n    \"main_events\": true,\n    \"heartbeat_minutes\": 15,\n    \"key_bindings\": {\n      \"add_project\": [\n        \"a\"\n      ],\n      \"attach\": [\n        \"Enter\"\n      ],\n      \"delete\": [\n        \"X\"\n      ],\n      \"detach\": [\n        \"Ctrl+]\"\n      ],\n      \"diagnostics\": [\n        \"i\"\n      ],\n      \"fold\": [\n        \"f\"\n      ],\n      \"help\": [\n        \"?\"\n      ],\n      \"move_down\": [\n        \"Down\",\n        \"j\"\n      ],\n      \"move_up\": [\n        \"Up\",\n        \"k\"\n      ],\n      \"new_session\": [\n        \"n\"\n      ],\n      \"next_session\": [\n        \"Alt+.\"\n      ],\n      \"next_waiting\": [\n        \"w\"\n      ],\n      \"previous_session\": [\n        \"Alt+,\"\n      ],\n      \"quick_prompt\": [\n        \"p\"\n      ],\n      \"quit\": [\n        \"q\"\n      ],\n      \"rename\": [\n        \"r\"\n      ],\n      \"settings\": [\n        \"s\"\n      ],\n      \"stop\": [\n        \"S\"\n      ]\n    }\n  }\n}\n";

/// A version-17 file with the main session setting on: what a write holds, whatever version of
/// file was loaded, because the setting of an older file loads on.
fn state_json_v17(
    next_project_id: u64,
    projects: &[(u64, &str, &str, bool, bool)],
    next_session_id: u64,
    sessions: &[common::SessionRowV5],
    bell_enabled: bool,
) -> String {
    common::state_json_v17(
        next_project_id,
        projects,
        next_session_id,
        sessions,
        bell_enabled,
        true,
    )
}

fn default_state() -> serde_json::Value {
    serde_json::json!({
        "version": 17,
        "next_project_id": 1,
        "projects": [],
        "next_session_id": 1,
        "sessions": [],
        "main_session": null,
        "settings": {
            "theme": "system",
            "mouse_enabled": true,
            "bell_enabled": true,
            "animation": true,
            "default_tool": null,
            "default_isolation": true,
            "session_limit": 10,
            "main_session": true,
            "main_events": true,
            "heartbeat_minutes": 15,
            "key_bindings": common::default_key_bindings_value()
        }
    })
}

fn parsed(path: &std::path::Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn first_launch_creates_a_private_directory_and_the_default_state() {
    let fixture = Fixture::new();

    let launched = fixture.launch_ok();

    assert_eq!(fixture.mode(&fixture.dir), 0o700);
    assert_eq!(fixture.mode(&fixture.state_file()), 0o600);
    // No credentials, prompts or tokens: the version and empty lists (FR-016).
    assert_eq!(parsed(&fixture.state_file()), default_state());
    assert_eq!(
        fs::read_to_string(fixture.state_file()).unwrap(),
        DEFAULT_TEXT
    );
    assert!(launched.app.notices.is_empty());
}

#[test]
fn an_existing_world_readable_directory_is_reduced_to_0700() {
    let fixture = Fixture::new();
    fixture.create_dir();
    fs::set_permissions(&fixture.dir, fs::Permissions::from_mode(0o755)).unwrap();

    let _launched = fixture.launch_ok();

    assert_eq!(fixture.mode(&fixture.dir), 0o700);
}

#[test]
fn a_valid_state_is_not_rewritten() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let bytes = b"{\"version\":1}";
    fs::write(fixture.state_file(), bytes).unwrap();
    fs::set_permissions(fixture.state_file(), fs::Permissions::from_mode(0o640)).unwrap();
    let modified = fs::metadata(fixture.state_file())
        .unwrap()
        .modified()
        .unwrap();

    let launched = fixture.launch_ok();

    assert_eq!(fs::read(fixture.state_file()).unwrap(), bytes);
    assert_eq!(fixture.mode(&fixture.state_file()), 0o640);
    assert_eq!(
        fs::metadata(fixture.state_file())
            .unwrap()
            .modified()
            .unwrap(),
        modified
    );
    assert!(launched.app.notices.is_empty());
    assert!(!fixture.dir.join("state.json.tmp").exists());
}

#[test]
fn unknown_fields_in_a_version_1_file_are_accepted() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let bytes = b"{\"version\":1,\"projects\":[{\"name\":\"x\"}],\"extra\":null}";
    fs::write(fixture.state_file(), bytes).unwrap();

    let launched = fixture.launch_ok();

    assert_eq!(fs::read(fixture.state_file()).unwrap(), bytes);
    assert!(launched.app.notices.is_empty());
}

/// Each damaged input with the verbatim error the notice must carry.
fn damaged_inputs() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("zero bytes", Vec::new()),
        ("not json", b"not json".to_vec()),
        ("array", b"[]".to_vec()),
        ("object without version", b"{}".to_vec()),
        ("string version", b"{\"version\":\"1\"}".to_vec()),
        ("version zero", b"{\"version\":0}".to_vec()),
        ("negative version", b"{\"version\":-1}".to_vec()),
    ]
}

#[test]
fn a_damaged_state_is_preserved_replaced_and_reported_once() {
    for (label, bytes) in damaged_inputs() {
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), &bytes).unwrap();

        let launched = fixture.launch_ok();

        let copy = fixture.damaged_path("");
        assert_eq!(fs::read(&copy).unwrap(), bytes, "{label}: copy bytes");
        assert_eq!(
            parsed(&fixture.state_file()),
            default_state(),
            "{label}: new state"
        );
        assert_eq!(fixture.mode(&fixture.state_file()), 0o600, "{label}");
        let notices = &launched.app.notices;
        assert_eq!(notices.len(), 1, "{label}: {notices:?}");
        let notice = &notices[0];
        assert_eq!(notice.kind, NoticeKind::DamagedState, "{label}");
        assert_eq!(notice.dismiss, Dismiss::OnNextNonQuitKey, "{label}");
        assert_eq!(
            notice.lines[0],
            format!(
                "Saved state could not be read, so defaults were loaded and no projects are listed. The damaged file was kept unchanged at {}. Running agents with no record are listed under Unassigned; add your projects again with a.",
                copy.display()
            ),
            "{label}"
        );
        assert!(
            notice.lines.len() >= 2 && !notice.lines[1].is_empty(),
            "{label}: the verbatim error follows: {notice:?}"
        );

        // A second launch finds a valid state: no notice, no second copy.
        drop(launched);
        let again = fixture.launch_ok();
        assert!(again.app.notices.is_empty(), "{label}");
        let copies = fs::read_dir(&fixture.dir)
            .unwrap()
            .filter(|entry| {
                entry
                    .as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with("state.json.damaged-")
            })
            .count();
        assert_eq!(copies, 1, "{label}");
    }
}

#[test]
fn a_state_file_that_is_a_directory_is_preserved_as_damaged() {
    let fixture = Fixture::new();
    fixture.create_dir();
    fs::create_dir(fixture.state_file()).unwrap();
    fs::write(fixture.state_file().join("inner"), b"x").unwrap();

    let launched = fixture.launch_ok();

    let copy = fixture.damaged_path("");
    assert!(copy.is_dir());
    assert_eq!(fs::read(copy.join("inner")).unwrap(), b"x");
    assert_eq!(parsed(&fixture.state_file()), default_state());
    let notice = &launched.app.notices[0];
    assert_eq!(notice.kind, NoticeKind::DamagedState);
    // The verbatim OS error is the second line.
    let os_error = std::io::Error::from_raw_os_error(21).to_string();
    assert!(notice.lines[1].contains(&os_error), "{notice:?}");
}

#[test]
fn the_notice_carries_the_parse_error_verbatim() {
    let fixture = Fixture::new();
    fixture.create_dir();
    fs::write(fixture.state_file(), b"not json").unwrap();
    let parse_error = serde_json::from_slice::<serde_json::Value>(b"not json")
        .unwrap_err()
        .to_string();

    let launched = fixture.launch_ok();

    let notice = &launched.app.notices[0];
    assert!(
        notice.lines[1..].join("\n").contains(&parse_error),
        "{notice:?} should contain {parse_error:?}"
    );
}

#[test]
fn an_existing_damaged_copy_is_never_overwritten() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let mut previous = Vec::new();

    // Three damaged states in a row, all at the same fixed time: names `-ts`, `-ts-2`, `-ts-3`.
    for (round, suffix) in ["", "-2", "-3"].into_iter().enumerate() {
        let bytes = format!("damaged round {round}").into_bytes();
        fs::write(fixture.state_file(), &bytes).unwrap();

        let launched = fixture.launch_ok();
        drop(launched);

        assert_eq!(fs::read(fixture.damaged_path(suffix)).unwrap(), bytes);
        previous.push((fixture.damaged_path(suffix), bytes));
        for (path, original) in &previous {
            assert_eq!(&fs::read(path).unwrap(), original, "{path:?} was changed");
        }
    }
}

#[test]
fn a_read_only_state_dir_with_damage_exits_unchanged() {
    let fixture = Fixture::new();
    fixture.create_dir();
    fs::write(fixture.state_file(), b"not json").unwrap();
    fs::set_permissions(&fixture.dir, fs::Permissions::from_mode(0o500)).unwrap();
    // A user who bypasses permission checks (root) cannot produce this failure.
    let bypassed = fs::File::create(fixture.dir.join("probe")).is_ok();
    let before = snapshot_dir(&fixture.dir);

    let result = fixture.launch();

    fs::set_permissions(&fixture.dir, fs::Permissions::from_mode(0o700)).unwrap();
    if bypassed {
        return;
    }
    let err = result.unwrap_err();
    assert!(
        matches!(
            err,
            LaunchError::StateDirUnusable { .. } | LaunchError::StateUnusable { .. }
        ),
        "{err:?}"
    );
    // The damaged file is as it was, and no copy, default, or temp file appeared.
    assert_eq!(fs::read(fixture.state_file()).unwrap(), b"not json");
    assert!(!fixture.damaged_path("").exists());
    assert!(!fixture.dir.join("state.json.tmp").exists());
    assert_eq!(snapshot_dir(&fixture.dir), before);
}

#[test]
fn a_state_from_a_newer_version_stops_launch_and_is_left_alone() {
    for bytes in [&b"{\"version\":18}"[..], &b"{\"version\":99,\"x\":1}"[..]] {
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), bytes).unwrap();
        let before = snapshot_dir(&fixture.dir);

        let err = fixture.launch().unwrap_err();

        assert!(
            matches!(
                &err,
                LaunchError::StateFromNewerVersion { path, found, supported: 17 }
                    if *path == fixture.state_file() && [18, 99].contains(found)
            ),
            "{err:?}"
        );
        assert!(
            err.user_message()
                .render()
                .contains("this build supports 17)"),
            "{err:?}"
        );
        // Bytes and names unchanged: no damaged copy, no temp file. Step 3 may add the lock
        // file, so entries that existed before must be identical rather than the whole listing.
        let after = snapshot_dir(&fixture.dir);
        assert_eq!(fs::read(fixture.state_file()).unwrap(), bytes);
        assert!(!fixture.damaged_path("").exists());
        assert!(!fixture.dir.join("state.json.tmp").exists());
        for (path, entry) in &before {
            assert_eq!(after.get(path), Some(entry), "{path:?}");
        }
    }
}

#[test]
fn a_leftover_temp_file_is_ignored_on_load_and_replaced_by_the_next_write() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let temp = fixture.dir.join("state.json.tmp");
    fs::write(&temp, b"half written garbage").unwrap();
    fs::set_permissions(&temp, fs::Permissions::from_mode(0o644)).unwrap();

    // Valid state next to a leftover temp file: loaded without a notice, temp file untouched.
    fs::write(fixture.state_file(), b"{\"version\":1}").unwrap();
    let launched = fixture.launch_ok();
    assert!(launched.app.notices.is_empty());
    assert_eq!(fs::read(&temp).unwrap(), b"half written garbage");
    drop(launched);

    // No state: the first write removes the leftover and the new state is valid.
    fs::remove_file(fixture.state_file()).unwrap();
    let launched = fixture.launch_ok();
    assert!(launched.app.notices.is_empty());
    assert!(!temp.exists());
    assert_eq!(parsed(&fixture.state_file()), default_state());
    assert_eq!(fixture.mode(&fixture.state_file()), 0o600);
}

#[test]
fn the_damaged_copy_name_uses_the_injected_clock() {
    // The fixed time of this file formats to the timestamp the other tests rely on.
    assert_eq!(
        format_utc_timestamp(UNIX_EPOCH + Duration::from_secs(FIXED_SECONDS)),
        FIXED_TIMESTAMP
    );
}

#[test]
fn a_clean_first_launch_leaves_only_the_lock_and_the_state_file() {
    let fixture = Fixture::new();
    let _launched = fixture.launch_ok();

    let names: Vec<String> = fs::read_dir(&fixture.dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(sorted, ["oxherd.lock", "state.json"], "{names:?}");
}

// ---- version 2 (contracts/state-store.md) ----

#[test]
fn a_version_1_file_loads_without_notice_and_is_never_rewritten() {
    for bytes in [
        &b"{\"version\":1}"[..],
        &b"{\"version\":1,\"projects\":[1,2]}"[..],
    ] {
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), bytes).unwrap();

        let launched = fixture.launch_ok();

        assert!(launched.app.notices.is_empty(), "{bytes:?}");
        assert_eq!(fs::read(fixture.state_file()).unwrap(), bytes);
        assert!(!fixture.damaged_path("").exists(), "{bytes:?}");
        assert!(!fixture.dir.join("state.json.tmp").exists());
    }
}

#[test]
fn a_valid_version_2_file_with_projects_loads_and_is_not_rewritten() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let text = common::state_json_v2(
        3,
        &[
            (1, "api", "/home/dev/code/api", true, false),
            (2, "notes", "/home/dev/notes", false, true),
        ],
    );
    fs::write(fixture.state_file(), &text).unwrap();
    let modified = fs::metadata(fixture.state_file())
        .unwrap()
        .modified()
        .unwrap();

    let launched = fixture.launch_ok();

    assert!(launched.app.notices.is_empty());
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
    assert_eq!(
        fs::metadata(fixture.state_file())
            .unwrap()
            .modified()
            .unwrap(),
        modified
    );
    assert!(!fixture.damaged_path("").exists());
}

#[test]
fn every_broken_version_2_rule_is_damaged_with_its_exact_reason() {
    let long_name = "x".repeat(256);
    let cases: Vec<(&str, String, String)> = vec![
        (
            "next_project_id 0",
            common::state_json_v2(0, &[]),
            "\"next_project_id\" is 0".to_string(),
        ),
        (
            "id 0",
            common::state_json_v2(2, &[(0, "api", "/tmp/x/api", true, false)]),
            "projects[0]: \"id\" is 0".to_string(),
        ),
        (
            "id not below next_project_id",
            common::state_json_v2(3, &[(5, "api", "/tmp/x/api", true, false)]),
            "projects[0]: \"id\" 5 is not below \"next_project_id\" 3".to_string(),
        ),
        (
            "duplicate id",
            common::state_json_v2(
                3,
                &[
                    (1, "api", "/tmp/x/api", true, false),
                    (1, "web", "/tmp/x/web", true, false),
                ],
            ),
            "projects[1]: \"id\" 1 duplicates projects[0]".to_string(),
        ),
        (
            "relative path",
            common::state_json_v2(2, &[(1, "api", "rel/api", true, false)]),
            "projects[0]: \"path\" is not absolute: rel/api".to_string(),
        ),
        (
            "duplicate path by case",
            common::state_json_v2(
                3,
                &[
                    (1, "api", "/tmp/x/api", true, false),
                    (2, "API", "/tmp/x/API", true, false),
                ],
            ),
            "projects[1]: \"path\" duplicates projects[0] (/tmp/x/api)".to_string(),
        ),
        (
            "empty name",
            common::state_json_v2(2, &[(1, "", "/tmp/x/api", true, false)]),
            "projects[0]: \"name\" is empty".to_string(),
        ),
        (
            "control character in name",
            common::state_json_v2(2, &[(1, "a\u{0}b", "/tmp/x/api", true, false)]),
            "projects[0]: \"name\" contains control characters".to_string(),
        ),
        (
            "long name",
            common::state_json_v2(2, &[(1, &long_name, "/tmp/x/api", true, false)]),
            "projects[0]: \"name\" is longer than 255 characters".to_string(),
        ),
        (
            "padded name",
            common::state_json_v2(2, &[(1, " api ", "/tmp/x/api", true, false)]),
            "projects[0]: \"name\" has surrounding whitespace".to_string(),
        ),
    ];

    for (label, text, reason) in cases {
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), &text).unwrap();

        let launched = fixture.launch_ok();

        assert_eq!(
            fs::read_to_string(fixture.damaged_path("")).unwrap(),
            text,
            "{label}: the damaged copy holds the original bytes"
        );
        assert_eq!(
            fs::read_to_string(fixture.state_file()).unwrap(),
            DEFAULT_TEXT,
            "{label}"
        );
        let notices = &launched.app.notices;
        assert_eq!(notices.len(), 1, "{label}: {notices:?}");
        assert_eq!(notices[0].kind, NoticeKind::DamagedState, "{label}");
        assert!(
            notices[0].lines[1..].contains(&reason),
            "{label}: {:?} should contain {reason:?}",
            notices[0].lines
        );
    }
}

#[test]
fn a_version_2_body_that_does_not_deserialize_is_damaged() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let text = "{\"version\":2,\"next_project_id\":1}";
    fs::write(fixture.state_file(), text).unwrap();
    let reason = "missing field `projects`";

    let launched = fixture.launch_ok();

    assert_eq!(fs::read_to_string(fixture.damaged_path("")).unwrap(), text);
    assert!(
        launched.app.notices[0].lines[1].starts_with(reason),
        "{:?}",
        launched.app.notices[0].lines
    );
}

#[test]
fn v2_file_loads_with_zero_sessions_and_is_not_rewritten() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let text = common::state_json_v2(2, &[(1, "api", "/home/dev/code/api", true, false)]);
    fs::write(fixture.state_file(), &text).unwrap();
    let modified = fs::metadata(fixture.state_file())
        .unwrap()
        .modified()
        .unwrap();

    let launched = fixture.launch_ok();

    assert!(launched.app.notices.is_empty());
    assert!(launched.app.sessions.sessions.is_empty());
    assert_eq!(launched.app.sessions.next_id, 1);
    assert_eq!(launched.app.projects.projects.len(), 1);
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
    assert_eq!(
        fs::metadata(fixture.state_file())
            .unwrap()
            .modified()
            .unwrap(),
        modified
    );
    assert!(!fixture.damaged_path("").exists());
}

#[test]
fn v1_file_loads_with_zero_sessions_and_is_not_rewritten() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let bytes = b"{\"version\":1}";
    fs::write(fixture.state_file(), bytes).unwrap();

    let launched = fixture.launch_ok();

    assert!(launched.app.notices.is_empty());
    assert!(launched.app.sessions.sessions.is_empty());
    assert_eq!(launched.app.sessions.next_id, 1);
    assert_eq!(fs::read(fixture.state_file()).unwrap(), bytes);
}

#[test]
fn a_valid_version_3_file_with_sessions_loads_and_is_not_rewritten() {
    let fixture = Fixture::new();
    fixture.create_dir();
    // Both records are Exited: a Working record is checked against the session host at launch
    // (step 5b) and written back when its agent is gone, which `tests/sessions.rs` covers.
    let text = common::state_json_v3(
        2,
        &[(1, "api", "/home/dev/code/api", true, false)],
        3,
        &[(1, 1, "fix-login", "exited"), (2, 1, "session-1", "exited")],
    );
    fs::write(fixture.state_file(), &text).unwrap();

    let launched = fixture.launch_ok();

    assert!(launched.app.notices.is_empty());
    let sessions = &launched.app.sessions;
    assert_eq!(sessions.next_id, 3);
    assert_eq!(sessions.sessions.len(), 2);
    assert_eq!(sessions.sessions[1].name, "session-1");
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
    assert!(!fixture.damaged_path("").exists());
}

/// One session row of `state_json_v3` over the one project of `broken_session_cases`.
const API_ROW: (u64, &str, &str, bool, bool) = (1, "api", "/tmp/x/api", true, false);

#[test]
fn every_broken_version_3_rule_is_damaged_with_its_exact_reason() {
    let long_name = "x".repeat(41);
    let v3 = |next: u64, sessions: &[(u64, u64, &str, &str)]| {
        common::state_json_v3(2, &[API_ROW], next, sessions)
    };
    // `(label, file text, reason)`; the cases that need a field the builder fixes are edited
    // from a valid text.
    let valid = v3(2, &[(1, 1, "a", "working")]);
    let edited = |from: &str, to: &str| {
        assert!(valid.contains(from), "{from}");
        valid.replacen(from, to, 1)
    };
    let cases: Vec<(&str, String, String)> = vec![
        (
            "next_session_id 0",
            v3(0, &[]),
            "\"next_session_id\" is 0".to_string(),
        ),
        (
            "id 0",
            v3(2, &[(0, 1, "a", "working")]),
            "sessions[0]: \"id\" is 0".to_string(),
        ),
        (
            "id not below the counter",
            v3(3, &[(5, 1, "a", "working")]),
            "sessions[0]: \"id\" 5 is not below \"next_session_id\" 3".to_string(),
        ),
        (
            "duplicate id",
            valid
                .replace(
                    "  ]\n}",
                    "  ,{\"id\":1,\"project_id\":1,\"name\":\"b\",\"tool\":\"claude\",\"isolated\":false,\"handle\":\"oxherd-1\",\"status\":\"working\",\"created_at\":1}]\n}",
                ),
            "sessions[1]: \"id\" 1 is used twice".to_string(),
        ),
        (
            "unknown project",
            v3(2, &[(1, 9, "a", "working")]),
            "sessions[0]: \"project_id\" 9 is not a registered project".to_string(),
        ),
        (
            "empty name",
            v3(2, &[(1, 1, "", "working")]),
            "sessions[0]: \"name\" is invalid: Name is required.".to_string(),
        ),
        (
            "long name",
            v3(2, &[(1, 1, &long_name, "working")]),
            "sessions[0]: \"name\" is invalid: Name must be at most 40 characters.".to_string(),
        ),
        (
            "name characters",
            v3(2, &[(1, 1, "a b", "working")]),
            "sessions[0]: \"name\" is invalid: Name may contain only letters, digits, and hyphens."
                .to_string(),
        ),
        (
            "name first character",
            v3(2, &[(1, 1, "-a", "working")]),
            "sessions[0]: \"name\" is invalid: Name must start with a letter or a digit."
                .to_string(),
        ),
        (
            "duplicate name by case",
            v3(3, &[(1, 1, "Fix", "working"), (2, 1, "fix", "exited")]),
            "sessions[1]: \"name\" \"fix\" is used twice in project 1 (names ignore letter case)"
                .to_string(),
        ),
        (
            "tool",
            edited("\"tool\": \"claude\"", "\"tool\": \"antigravity\""),
            "sessions[0]: \"tool\" \"antigravity\" is not a supported tool".to_string(),
        ),
        (
            "isolated",
            edited("\"isolated\": false", "\"isolated\": true"),
            "sessions[0]: \"isolated\" is true, which this version does not support".to_string(),
        ),
        (
            "handle",
            edited("\"handle\": \"oxherd-1\"", "\"handle\": \"oxherd-01\""),
            "sessions[0]: \"handle\" \"oxherd-01\" is not \"oxherd-1\"".to_string(),
        ),
        (
            "status",
            v3(2, &[(1, 1, "a", "paused")]),
            "sessions[0]: \"status\" \"paused\" is not \"starting\", \"working\", \"waiting\", \"idle\" or \"exited\""
                .to_string(),
        ),
    ];

    for (label, text, reason) in cases {
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), &text).unwrap();

        let launched = fixture.launch_ok();

        assert_eq!(
            fs::read_to_string(fixture.damaged_path("")).unwrap(),
            text,
            "{label}: the damaged copy holds the original bytes"
        );
        assert_eq!(
            fs::read_to_string(fixture.state_file()).unwrap(),
            DEFAULT_TEXT,
            "{label}"
        );
        let notices = &launched.app.notices;
        assert_eq!(notices.len(), 1, "{label}: {notices:?}");
        assert_eq!(notices[0].kind, NoticeKind::DamagedState, "{label}");
        assert!(
            notices[0].lines[1..].contains(&reason),
            "{label}: {:?} should contain {reason:?}",
            notices[0].lines
        );
        assert!(launched.app.sessions.sessions.is_empty(), "{label}");
    }
}

#[test]
fn a_version_3_body_that_does_not_deserialize_is_damaged_with_the_serde_error() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let text = "{\"version\":3,\"next_project_id\":1,\"projects\":[],\"sessions\":[]}";
    fs::write(fixture.state_file(), text).unwrap();

    let launched = fixture.launch_ok();

    assert_eq!(fs::read_to_string(fixture.damaged_path("")).unwrap(), text);
    assert!(
        launched.app.notices[0].lines[1].starts_with("missing field `next_session_id`"),
        "{:?}",
        launched.app.notices[0].lines
    );
}

#[test]
fn a_session_write_leaves_a_private_file_with_the_sessions_in_the_exact_format() {
    let fixture = Fixture::new();
    fixture.create_dir();
    fixture.live(&[2]);
    let seed = common::state_json_v3(
        2,
        &[(1, "api", "/tmp/x/api", true, false)],
        3,
        &[
            (1, 1, "fix-login", "exited"),
            (2, 1, "session-1", "working"),
        ],
    );
    fs::write(fixture.state_file(), &seed).unwrap();
    fs::set_permissions(fixture.state_file(), fs::Permissions::from_mode(0o640)).unwrap();
    let mut launched = fixture.launch_ok();

    // Folding is a write of both lists: the sessions are carried unchanged.
    send(&mut launched, common::key('f'));

    let expected = state_json_v17(
        2,
        &[(1, "api", "/tmp/x/api", true, true)],
        3,
        &[
            (1, 1, "fix-login", "exited", None, None),
            (2, 1, "session-1", "working", None, None),
        ],
        true,
    );
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), expected);
    assert_eq!(fixture.mode(&fixture.state_file()), 0o600);
    assert_eq!(fixture.mode(&fixture.dir), 0o700);
    assert!(!fixture.dir.join("state.json.tmp").exists());
}

#[test]
fn a_sentinel_environment_value_never_appears_in_saved_state() {
    const SENTINEL: &str = "oxherd-sentinel-4f1c9b7e";
    let fixture = Fixture::new();
    fixture.create_dir();
    let seed = common::state_json_v3(
        2,
        &[(1, "api", "/tmp/x/api", true, false)],
        2,
        &[(1, 1, "session-1", "working")],
    );
    fs::write(fixture.state_file(), seed).unwrap();
    let launch_env = LaunchEnv {
        agent_env: vec![(OsString::from("OXHERD_SENTINEL"), OsString::from(SENTINEL))],
        ..fixture.launch_env.clone()
    };
    let mut launched = common::serialized(|| run_launch(&launch_env, &fixture.deps())).unwrap();

    // Writes of both lists: a fold and an unfold.
    send(&mut launched, common::key('f'));
    send(&mut launched, common::key('f'));

    let after = fs::read_to_string(fixture.state_file()).unwrap();
    assert!(after.contains("session-1"), "the write happened");
    for entry in fs::read_dir(&fixture.dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            let text = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
            assert!(!text.contains(SENTINEL), "{path:?}");
            assert!(!text.contains("OXHERD_SENTINEL"), "{path:?}");
        }
    }
}

// ---- files written by the project operations ----

/// Asserts that `state.json` in `env` is the file contracts/state-store.md describes: exactly
/// `expected` (byte for byte), loadable as `Valid`, mode `0600` in a `0700` directory, and no
/// temp file left behind.
fn assert_state_on_disk(env: &TempEnv, expected: &str, after: &str) {
    let dir = common::state_dir(env);
    let file = dir.join("state.json");
    assert_eq!(
        fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
        0o700,
        "state directory mode after {after}"
    );
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600,
        "state.json mode after {after}"
    );
    assert!(
        !dir.join("state.json.tmp").exists(),
        "temp file left after {after}"
    );
    assert_eq!(
        String::from_utf8(common::read_state(env)).unwrap(),
        expected,
        "state.json after {after}"
    );
    assert!(
        matches!(
            store::load(&file, &file.with_file_name("worktrees")),
            LoadOutcome::Valid(_)
        ),
        "state.json is not Valid after {after}"
    );
}

fn send(launched: &mut Launched, event: Event) {
    launched.app.handle_event(&event, &mut launched.services);
}

/// `a`, the path, `Enter`.
fn add(launched: &mut Launched, path: &str) {
    send(launched, common::key('a'));
    for c in path.chars() {
        send(launched, common::key(c));
    }
    send(launched, common::press(KeyCode::Enter, KeyModifiers::NONE));
}

#[test]
fn add_rename_fold_and_remove_each_leave_a_private_valid_file_in_the_exact_format() {
    let env = TempEnv::new();
    let api = env.home().join("api");
    let notes = env.home().join("notes");
    fs::create_dir_all(&api).unwrap();
    fs::create_dir_all(&notes).unwrap();
    let api_path = common::canonical(&api).to_str().unwrap().to_string();
    let notes_path = common::canonical(&notes).to_str().unwrap().to_string();
    let mut launched = common::launch_in_process(&env, &env.home());

    add(&mut launched, &api_path);
    add(&mut launched, &notes_path);
    assert_state_on_disk(
        &env,
        &common::state_json(
            3,
            &[
                (1, "api", &api_path, false, false),
                (2, "notes", &notes_path, false, false),
            ],
        ),
        "add",
    );

    send(&mut launched, common::key('f'));
    assert_state_on_disk(
        &env,
        &common::state_json(
            3,
            &[
                (1, "api", &api_path, false, false),
                (2, "notes", &notes_path, false, true),
            ],
        ),
        "fold",
    );

    send(&mut launched, common::key('r'));
    // The input is pre-filled with "notes".
    for _ in 0.."notes".len() {
        send(
            &mut launched,
            common::press(KeyCode::Backspace, KeyModifiers::NONE),
        );
    }
    for c in "memo".chars() {
        send(&mut launched, common::key(c));
    }
    send(
        &mut launched,
        common::press(KeyCode::Enter, KeyModifiers::NONE),
    );
    assert_state_on_disk(
        &env,
        &common::state_json(
            3,
            &[
                (1, "api", &api_path, false, false),
                (2, "memo", &notes_path, false, true),
            ],
        ),
        "rename",
    );

    send(&mut launched, common::key('X'));
    send(&mut launched, common::key('y'));
    assert_state_on_disk(
        &env,
        &common::state_json(3, &[(1, "api", &api_path, false, false)]),
        "remove",
    );
}

// ---- version 4: isolated workspaces ----

const BASE_ID: &str = "55100d24a492c8a038d7c2018ce0d40b09876d31";
const V4_API: (u64, &str, &str, bool, bool) = (1, "api", "/home/dev/code/api", true, false);

/// The saved row of the workspace of `name` over `V4_API`.
fn workspace_row(name: &str) -> common::WorkspaceRow {
    common::WorkspaceRow {
        path: format!("/home/dev/code/api-oxherd/{name}"),
        branch: format!("oxherd/{name}"),
        base: BASE_ID.to_string(),
        removed: false,
    }
}

/// A version-4 file over `V4_API` with the sessions `(id, name, status, workspace)`.
fn v4_text(sessions: &[(u64, &str, &str, Option<common::WorkspaceRow>)]) -> String {
    let next = sessions.iter().map(|row| row.0).max().unwrap_or(0) + 1;
    let rows: Vec<_> = sessions
        .iter()
        .map(|(id, name, status, workspace)| (*id, 1, *name, *status, workspace.clone()))
        .collect();
    common::state_json_v4(2, &[V4_API], next, &rows)
}

#[test]
fn v3_file_loads_with_zero_isolated_sessions_and_is_not_rewritten() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let text = common::state_json_v3(
        2,
        &[(1, "api", "/home/dev/code/api", true, false)],
        3,
        &[(1, 1, "fix-login", "exited"), (2, 1, "notes", "exited")],
    );
    assert!(!text.contains("workspace"));
    fs::write(fixture.state_file(), &text).unwrap();

    let mut launched = fixture.launch_ok();

    assert!(launched.app.notices.is_empty());
    let sessions = &launched.app.sessions.sessions;
    assert_eq!(sessions.len(), 2);
    assert!(
        sessions
            .iter()
            .all(|s| !s.isolated && s.workspace.is_none())
    );
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
    assert!(!fixture.damaged_path("").exists());

    // The first change writes version 5, with every session carrying `"workspace": null` and
    // `"status_since": null`.
    send(&mut launched, common::key('f'));
    assert_eq!(
        fs::read_to_string(fixture.state_file()).unwrap(),
        state_json_v17(
            2,
            &[(1, "api", "/home/dev/code/api", true, true)],
            3,
            &[
                (1, 1, "fix-login", "exited", None, None),
                (2, 1, "notes", "exited", None, None)
            ],
            true
        )
    );
}

#[test]
fn a_valid_version_4_file_round_trips_an_isolated_session() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let text = v4_text(&[
        (1, "notes", "exited", None),
        (2, "fix-login", "exited", Some(workspace_row("fix-login"))),
    ]);
    fs::write(fixture.state_file(), &text).unwrap();

    let mut launched = fixture.launch_ok();

    assert!(launched.app.notices.is_empty());
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
    let session = &launched.app.sessions.sessions[1];
    assert!(session.isolated);
    let workspace = session.workspace.as_ref().unwrap();
    assert_eq!(
        workspace.path,
        PathBuf::from("/home/dev/code/api-oxherd/fix-login")
    );
    assert_eq!(workspace.branch, "oxherd/fix-login");
    assert_eq!(workspace.base.as_str(), BASE_ID);
    assert!(!workspace.removed);

    send(&mut launched, common::key('f'));

    let written = fs::read_to_string(fixture.state_file()).unwrap();
    assert_eq!(
        written,
        state_json_v17(
            2,
            &[(1, "api", "/home/dev/code/api", true, true)],
            3,
            &[
                (1, 1, "notes", "exited", None, None),
                (
                    2,
                    1,
                    "fix-login",
                    "exited",
                    None,
                    Some(workspace_row("fix-login"))
                ),
            ],
            true
        )
    );
    // Nothing derived from git or the screen is ever written (FR-025).
    for never in [
        "changed",
        "unmerged",
        "available",
        "uncommitted",
        "observed",
    ] {
        assert!(!written.contains(never), "{never}");
    }
    assert_eq!(fixture.mode(&fixture.state_file()), 0o600);
    assert_eq!(fixture.mode(&fixture.dir), 0o700);
}

#[test]
fn every_broken_version_4_workspace_rule_is_damaged_with_its_exact_reason() {
    let isolated = |change: &dyn Fn(&mut common::WorkspaceRow)| {
        let mut row = workspace_row("fix");
        change(&mut row);
        v4_text(&[(1, "fix", "exited", Some(row))])
    };
    let valid = isolated(&|_| {});
    let edited = |from: &str, to: &str| {
        assert!(valid.contains(from), "{from}");
        valid.replacen(from, to, 1)
    };
    let cases: Vec<(&str, String, String)> = vec![
        (
            "isolated without workspace",
            v4_text(&[(1, "fix", "exited", None)]).replacen(
                "\"isolated\": false",
                "\"isolated\": true",
                1,
            ),
            "sessions[0]: \"isolated\" is true but \"workspace\" is null".to_string(),
        ),
        (
            "workspace without isolated",
            edited("\"isolated\": true", "\"isolated\": false"),
            "sessions[0]: \"isolated\" is false but \"workspace\" is set".to_string(),
        ),
        (
            "path",
            isolated(&|row| row.path = "/home/dev/code/api-oxherd/other".to_string()),
            "sessions[0]: \"workspace\" (path \"/home/dev/code/api-oxherd/other\", branch \"oxherd/fix\") matches neither the current nor the earlier layout"
                .to_string(),
        ),
        (
            "branch",
            isolated(&|row| row.branch = "oxherd/Fix".to_string()),
            "sessions[0]: \"workspace\" (path \"/home/dev/code/api-oxherd/fix\", branch \"oxherd/Fix\") matches neither the current nor the earlier layout"
                .to_string(),
        ),
        (
            "base length",
            isolated(&|row| row.base = BASE_ID[..39].to_string()),
            format!(
                "sessions[0]: \"workspace.base\" \"{}\" is not a full hexadecimal commit id",
                &BASE_ID[..39]
            ),
        ),
        (
            "base case",
            isolated(&|row| row.base = BASE_ID.to_uppercase()),
            format!(
                "sessions[0]: \"workspace.base\" \"{}\" is not a full hexadecimal commit id",
                BASE_ID.to_uppercase()
            ),
        ),
    ];

    for (label, text, reason) in cases {
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), &text).unwrap();

        let launched = fixture.launch_ok();

        assert_eq!(
            fs::read_to_string(fixture.damaged_path("")).unwrap(),
            text,
            "{label}: the damaged copy holds the original bytes"
        );
        assert_eq!(
            fs::read_to_string(fixture.state_file()).unwrap(),
            DEFAULT_TEXT,
            "{label}"
        );
        let notices = &launched.app.notices;
        assert_eq!(notices.len(), 1, "{label}: {notices:?}");
        assert_eq!(notices[0].kind, NoticeKind::DamagedState, "{label}");
        assert!(
            notices[0].lines[1..].contains(&reason),
            "{label}: {:?} should contain {reason:?}",
            notices[0].lines
        );
        assert!(launched.app.sessions.sessions.is_empty(), "{label}");
    }
}

// ---- version 5: live status ----

/// A version-5 file over `V4_API` with the sessions `(id, name, status, status_since)`, none
/// isolated.
fn v5_text(sessions: &[(u64, &str, &str, Option<u64>)]) -> String {
    let next = sessions.iter().map(|row| row.0).max().unwrap_or(0) + 1;
    let rows: Vec<_> = sessions
        .iter()
        .map(|(id, name, status, since)| (*id, 1, *name, *status, *since, None))
        .collect();
    common::state_json_v5(2, &[V4_API], next, &rows)
}

/// The version-12 text a fold of `V4_API` writes over sessions that are all non-isolated.
fn v5_text_folded(sessions: &[(u64, &str, &str, Option<u64>)]) -> String {
    let next = sessions.iter().map(|row| row.0).max().unwrap_or(0) + 1;
    let rows: Vec<_> = sessions
        .iter()
        .map(|(id, name, status, since)| (*id, 1, *name, *status, *since, None))
        .collect();
    state_json_v17(
        2,
        &[(1, "api", "/home/dev/code/api", true, true)],
        next,
        &rows,
        true,
    )
}

#[test]
fn v4_loads_with_null_since_not_rewritten() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let text = v4_text(&[(1, "notes", "exited", None), (2, "fix", "exited", None)]);
    assert!(!text.contains("status_since"));
    fs::write(fixture.state_file(), &text).unwrap();

    let mut launched = fixture.launch_ok();

    assert!(launched.app.notices.is_empty());
    let sessions = &launched.app.sessions.sessions;
    assert_eq!(sessions.len(), 2);
    assert!(sessions.iter().all(|s| s.status_since.is_none()));
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
    assert!(!fixture.damaged_path("").exists());

    // The first change writes version 5, with every session carrying `"status_since": null`.
    send(&mut launched, common::key('f'));
    assert_eq!(
        fs::read_to_string(fixture.state_file()).unwrap(),
        v5_text_folded(&[(1, "notes", "exited", None), (2, "fix", "exited", None)])
    );
}

#[test]
fn v3_loads_with_null_since_not_rewritten() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let text = common::state_json_v3(
        2,
        &[(1, "api", "/home/dev/code/api", true, false)],
        3,
        &[(1, 1, "fix-login", "exited"), (2, 1, "notes", "exited")],
    );
    fs::write(fixture.state_file(), &text).unwrap();

    let mut launched = fixture.launch_ok();

    assert!(launched.app.notices.is_empty());
    let sessions = &launched.app.sessions.sessions;
    assert!(sessions.iter().all(|s| s.status_since.is_none()));
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);

    send(&mut launched, common::key('f'));
    assert_eq!(
        fs::read_to_string(fixture.state_file()).unwrap(),
        v5_text_folded(&[
            (1, "fix-login", "exited", None),
            (2, "notes", "exited", None)
        ])
    );
}

#[test]
fn status_values_all_five() {
    const STATUSES: [&str; 5] = ["starting", "working", "waiting", "idle", "exited"];
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("state.json");
    for version in [3u8, 4, 5] {
        for status in STATUSES {
            let text = match version {
                3 => common::state_json_v3(2, &[V4_API], 2, &[(1, 1, "a", status)]),
                4 => v4_text(&[(1, "a", status, None)]),
                _ => v5_text(&[(1, "a", status, Some(1_797_239_300))]),
            };
            fs::write(&file, &text).unwrap();

            let LoadOutcome::Valid(state) = store::load(&file, &file.with_file_name("worktrees"))
            else {
                panic!("version {version}, status {status}: not Valid");
            };

            assert_eq!(state.sessions[0].status, status);
            let list = oxherd::sessions::SessionList::from(&state);
            assert_eq!(
                list.sessions[0].status,
                oxherd::sessions::SessionStatus::parse(status).unwrap(),
                "version {version}, status {status}"
            );
        }
    }
}

#[test]
fn v5_status_that_is_none_of_the_five_is_damaged_with_the_exact_reason() {
    let text = v5_text(&[(1, "a", "paused", Some(5))]);
    assert_damaged_with(
        &text,
        "sessions[0]: \"status\" \"paused\" is not \"starting\", \"working\", \"waiting\", \"idle\" or \"exited\"",
    );
}

#[test]
fn v5_session_without_status_since_is_damaged_with_the_serde_error() {
    let valid = v5_text(&[(1, "a", "exited", Some(5))]);
    let text = valid.replacen("      \"status_since\": 5,\n", "", 1);
    assert_ne!(text, valid);
    assert_damaged_with(&text, "missing field `status_since`");
}

#[test]
fn v5_status_since_of_the_wrong_type_is_damaged_with_the_serde_error() {
    let valid = v5_text(&[(1, "a", "exited", Some(5))]);
    for (label, wrong, reason) in [
        (
            "string",
            "\"status_since\": \"5\"",
            "invalid type: string \"5\", expected u64",
        ),
        (
            "negative",
            "\"status_since\": -5",
            "invalid value: integer `-5`, expected u64",
        ),
    ] {
        let text = valid.replacen("\"status_since\": 5", wrong, 1);
        assert_ne!(text, valid, "{label}");
        assert_damaged_with(&text, reason);
    }
}

/// Launches over `text` as `state.json` and asserts it was set aside as damaged with a reason
/// that starts with `reason`.
fn assert_damaged_with(text: &str, reason: &str) {
    let fixture = Fixture::new();
    fixture.create_dir();
    fs::write(fixture.state_file(), text).unwrap();

    let launched = fixture.launch_ok();

    assert_eq!(fs::read_to_string(fixture.damaged_path("")).unwrap(), text);
    assert_eq!(
        fs::read_to_string(fixture.state_file()).unwrap(),
        DEFAULT_TEXT
    );
    let notices = &launched.app.notices;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].kind, NoticeKind::DamagedState);
    assert!(
        notices[0].lines[1..]
            .iter()
            .any(|line| line.starts_with(reason)),
        "{:?} should start with {reason:?}",
        notices[0].lines
    );
    assert!(launched.app.sessions.sessions.is_empty());
}

#[test]
fn v5_status_since_round_trips_including_null() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let rows = [
        (1, "notes", "exited", Some(1_797_239_300)),
        (2, "fix", "exited", None),
    ];
    let text = v5_text(&rows);
    assert!(text.contains("\"status_since\": 1797239300"));
    assert!(text.contains("\"status_since\": null"));
    fs::write(fixture.state_file(), &text).unwrap();

    let mut launched = fixture.launch_ok();

    assert!(launched.app.notices.is_empty());
    let sessions = &launched.app.sessions.sessions;
    assert_eq!(sessions[0].status_since, Some(1_797_239_300));
    assert_eq!(sessions[1].status_since, None);
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);

    send(&mut launched, common::key('f'));

    assert_eq!(
        fs::read_to_string(fixture.state_file()).unwrap(),
        v5_text_folded(&rows)
    );
}

// ---- version 6: the attention-bell setting ----

/// Every version from 1 to 5, each valid by its own rules, as `(label, text)`.
fn old_versions() -> Vec<(&'static str, String)> {
    vec![
        ("v1", "{\"version\":1}".to_string()),
        ("v2", common::state_json_v2(2, &[V4_API])),
        (
            "v3",
            common::state_json_v3(2, &[V4_API], 2, &[(1, 1, "a", "exited")]),
        ),
        ("v4", v4_text(&[(1, "a", "exited", None)])),
        ("v5", v5_text(&[(1, "a", "exited", Some(1_797_239_300))])),
    ]
}

#[test]
fn v1_to_v5_load_with_bell_on() {
    for (label, text) in old_versions() {
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), &text).unwrap();

        let LoadOutcome::Valid(state) = store::load(
            &fixture.state_file(),
            &fixture.state_file().with_file_name("worktrees"),
        ) else {
            panic!("{label}: not Valid");
        };
        assert!(state.settings.bell_enabled, "{label}");

        let launched = fixture.launch_ok();

        assert!(launched.app.settings.bell_enabled, "{label}");
        assert!(launched.app.notices.is_empty(), "{label}");
        assert_eq!(
            fs::read_to_string(fixture.state_file()).unwrap(),
            text,
            "{label}: not rewritten at load"
        );
    }
}

#[test]
fn v6_round_trips_both_values() {
    for bell_enabled in [true, false] {
        let fixture = Fixture::new();
        fixture.create_dir();
        let text = common::state_json_v6(2, &[V4_API], 1, &[], bell_enabled);
        fs::write(fixture.state_file(), &text).unwrap();

        let launched = fixture.launch_ok();

        assert_eq!(launched.app.settings.bell_enabled, bell_enabled);
        assert!(launched.app.notices.is_empty());
        assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
    }
}

#[test]
fn v6_missing_settings_is_damaged() {
    let text = common::state_json_with_raw_settings(6, None);
    assert!(!text.contains("settings"));
    assert_damaged_with(&text, "missing field `settings`");
}

#[test]
fn v6_bad_bell_enabled_is_damaged() {
    use serde_json::json;
    let cases = [
        ("absent", json!({}), "missing field `bell_enabled`"),
        (
            "string",
            json!({ "bell_enabled": "yes" }),
            "invalid type: string \"yes\", expected a boolean",
        ),
        (
            "number",
            json!({ "bell_enabled": 1 }),
            "invalid type: integer `1`, expected a boolean",
        ),
        (
            "null",
            json!({ "bell_enabled": null }),
            "invalid type: null, expected a boolean",
        ),
        (
            "settings is not an object",
            json!(true),
            "invalid type: boolean `true`, expected struct StoredSettings",
        ),
    ];
    for (label, settings, reason) in cases {
        let text = common::state_json_with_raw_settings(6, Some(settings));
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), &text).unwrap();

        let launched = fixture.launch_ok();

        assert_eq!(
            fs::read_to_string(fixture.damaged_path("")).unwrap(),
            text,
            "{label}: copy kept aside"
        );
        assert_eq!(
            fs::read_to_string(fixture.state_file()).unwrap(),
            DEFAULT_TEXT,
            "{label}: defaults loaded"
        );
        assert!(launched.app.settings.bell_enabled, "{label}");
        let notices = &launched.app.notices;
        assert_eq!(notices.len(), 1, "{label}: {notices:?}");
        assert_eq!(notices[0].kind, NoticeKind::DamagedState, "{label}");
        assert!(
            notices[0].lines[1..]
                .iter()
                .any(|line| line.starts_with(reason)),
            "{label}: {:?} should start with {reason:?}",
            notices[0].lines
        );
    }
}

#[test]
fn v6_unknown_settings_fields_are_ignored_and_not_written_back() {
    let env = TempEnv::new();
    let api = env.home().join("api");
    fs::create_dir_all(&api).unwrap();
    let api_path = common::canonical(&api).to_str().unwrap().to_string();
    common::seed_state(
        &env,
        &common::state_json_with_raw_settings(
            6,
            Some(serde_json::json!({ "bell_enabled": false, "volume": 3 })),
        ),
    );
    let mut launched = common::launch_in_process(&env, &env.home());

    assert!(launched.app.notices.is_empty());
    assert!(!launched.app.settings.bell_enabled);
    add(&mut launched, &api_path);

    assert_state_on_disk(
        &env,
        &state_json_v17(2, &[(1, "api", &api_path, false, false)], 1, &[], false),
        "add",
    );
}

#[test]
fn writes_keep_the_loaded_bell_setting() {
    let env = TempEnv::new();
    let api = env.home().join("api");
    let notes = env.home().join("notes");
    fs::create_dir_all(&api).unwrap();
    fs::create_dir_all(&notes).unwrap();
    let api_path = common::canonical(&api).to_str().unwrap().to_string();
    let notes_path = common::canonical(&notes).to_str().unwrap().to_string();
    common::seed_state(&env, &common::state_json_v6(1, &[], 1, &[], false));
    let mut launched = common::launch_in_process(&env, &env.home());
    assert!(!launched.app.settings.bell_enabled);
    let both = |notes_name: &str, notes_folded: bool| {
        state_json_v17(
            3,
            &[
                (1, "api", &api_path, false, false),
                (2, notes_name, &notes_path, false, notes_folded),
            ],
            1,
            &[],
            false,
        )
    };

    add(&mut launched, &api_path);
    add(&mut launched, &notes_path);
    assert_state_on_disk(&env, &both("notes", false), "add");

    send(&mut launched, common::key('f'));
    assert_state_on_disk(&env, &both("notes", true), "fold");

    send(&mut launched, common::key('r'));
    for _ in 0.."notes".len() {
        send(
            &mut launched,
            common::press(KeyCode::Backspace, KeyModifiers::NONE),
        );
    }
    for c in "memo".chars() {
        send(&mut launched, common::key(c));
    }
    send(
        &mut launched,
        common::press(KeyCode::Enter, KeyModifiers::NONE),
    );
    assert_state_on_disk(&env, &both("memo", true), "rename");

    send(&mut launched, common::key('X'));
    send(&mut launched, common::key('y'));
    assert_state_on_disk(
        &env,
        &state_json_v17(3, &[(1, "api", &api_path, false, false)], 1, &[], false),
        "remove",
    );
}

#[test]
fn version_18_is_newer() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let bytes = common::state_json_v7(1, &[], 1, &[], true).replacen(
        "\"version\": 7",
        "\"version\": 18",
        1,
    );
    fs::write(fixture.state_file(), &bytes).unwrap();

    let err = fixture.launch().unwrap_err();

    assert!(
        matches!(
            &err,
            LaunchError::StateFromNewerVersion {
                found: 18,
                supported: 17,
                ..
            }
        ),
        "{err:?}"
    );
    assert!(
        err.user_message()
            .render()
            .contains("this build supports 17)")
    );
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), bytes);
    assert!(!fixture.damaged_path("").exists());
}

// ---- version 15 (023): the main session record and setting, `contracts/state-format.md` §4 ----

const V15_NOTES: (u64, &str, &str, bool, bool) = (2, "notes", "/home/dev/code/notes", false, true);

/// US6-1, SC-007: a version-14 file opens with all of its projects, sessions and settings; the
/// load writes nothing, and the first change writes the current version with both new keys.
#[test]
fn a_version_14_state_opens_with_every_project_session_and_setting() {
    let fixture = Fixture::new();
    fixture.create_dir();
    fixture.live(&[1, 2]);
    let sessions = [
        (1, 1, "alpha", "working", Some(1_797_239_300), None),
        (2, 2, "beta", "idle", Some(1_797_239_310), None),
    ];
    let text = common::state_json_v14(3, &[V4_API, V15_NOTES], 3, &sessions, false).replacen(
        "\"session_limit\": 10",
        "\"session_limit\": 7",
        1,
    );
    assert!(!text.contains("main_session"));
    fs::write(fixture.state_file(), &text).unwrap();

    let mut launched = fixture.launch_ok();

    assert_loaded(&launched);
    let names: Vec<_> = launched
        .app
        .projects
        .projects
        .iter()
        .map(|project| (project.name.as_str(), project.folded))
        .collect();
    assert_eq!(names, [("api", false), ("notes", true)]);
    let sessions: Vec<_> = launched
        .app
        .sessions
        .sessions
        .iter()
        .map(|session| session.name.as_str())
        .collect();
    assert_eq!(sessions, ["alpha", "beta"]);
    let settings = &launched.app.settings;
    assert!(!settings.bell_enabled);
    assert_eq!(
        settings.session_limit,
        oxherd::settings::SessionLimit::parse("7").unwrap()
    );
    assert!(
        settings.main_session,
        "the setting of an older file loads on"
    );
    assert!(!fixture.damaged_path("").exists());
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);

    // The first change writes version 17 with `"main_session": null` and the setting on.
    send(&mut launched, common::key('f'));
    let written = parsed(&fixture.state_file());
    assert_eq!(written["version"], 17);
    assert!(written["main_session"].is_null());
    assert_eq!(written["settings"]["main_session"], true);
    assert_eq!(written["settings"]["main_events"], true);
    assert_eq!(written["settings"]["heartbeat_minutes"], 15);
    assert_eq!(written["settings"]["bell_enabled"], false);
    assert_eq!(written["settings"]["session_limit"], 7);
    assert_eq!(written["projects"].as_array().unwrap().len(), 2);
    assert_eq!(written["sessions"].as_array().unwrap().len(), 2);
    assert_eq!(fixture.mode(&fixture.state_file()), 0o600);
    assert!(!fixture.dir.join("state.json.tmp").exists());
}

/// US6-2: a version-15 file that lacks either new key is damaged: kept aside, defaults loaded, one
/// notice.
#[test]
fn a_version_15_file_missing_either_key_is_kept_aside_with_one_notice() {
    let full = state_json_v17(2, &[V4_API], 1, &[], true);
    let cases = [
        (
            "top level",
            full.replacen("  \"main_session\": null,\n", "", 1),
        ),
        (
            "setting",
            full.replacen("    \"main_session\": true,\n", "", 1),
        ),
    ];
    for (label, text) in cases {
        assert_ne!(text, full, "{label}: the key was removed");
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), &text).unwrap();

        let launched = fixture.launch_ok();

        assert_eq!(
            fs::read_to_string(fixture.damaged_path("")).unwrap(),
            text,
            "{label}"
        );
        assert_eq!(parsed(&fixture.state_file()), default_state(), "{label}");
        let kinds: Vec<_> = launched.app.notices.iter().map(|n| n.kind).collect();
        assert_eq!(kinds, [NoticeKind::DamagedState], "{label}");
    }
}

/// A record with a tool or a status that is not known is dropped without a notice, and the rest of
/// the file loads.
#[test]
fn a_main_session_record_with_an_unknown_tool_is_dropped_with_no_notice() {
    let full = state_json_v17(2, &[V4_API], 1, &[], true);
    for (label, tool, status) in [("tool", "gemini", "idle"), ("status", "claude", "dancing")] {
        let record = format!(
            "  \"main_session\": {{\n    \"tool\": \"{tool}\",\n    \"status\": \"{status}\",\n    \"status_since\": 1797239287,\n    \"created_at\": 1797239200\n  }},\n"
        );
        let text = full.replacen("  \"main_session\": null,\n", &record, 1);
        assert_ne!(text, full, "{label}");
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), &text).unwrap();

        let launched = fixture.launch_ok();

        assert!(launched.app.notices.is_empty(), "{label}");
        assert!(!fixture.damaged_path("").exists(), "{label}");
        assert_eq!(launched.app.projects.projects.len(), 1, "{label}");
        assert_eq!(launched.app.projects.projects[0].name, "api", "{label}");
    }
}

// ---- version 16 (024): `main_events` and `heartbeat_minutes`, `contracts/settings-and-state.md` ----

/// US6, SC-011: a version-15 file opens with all of its projects, sessions and settings and both
/// event settings at their defaults; the load writes nothing, and the first change writes version
/// 16 with both keys.
#[test]
fn v15_file_migrates_with_event_defaults() {
    let fixture = Fixture::new();
    fixture.create_dir();
    fixture.live(&[1, 2]);
    let sessions = [
        (1, 1, "alpha", "working", Some(1_797_239_300), None),
        (2, 2, "beta", "idle", Some(1_797_239_310), None),
    ];
    let text = common::state_json_v15(3, &[V4_API, V15_NOTES], 3, &sessions, false, false)
        .replacen("\"session_limit\": 10", "\"session_limit\": 7", 1);
    assert!(!text.contains("main_events"));
    assert!(!text.contains("heartbeat_minutes"));
    fs::write(fixture.state_file(), &text).unwrap();

    let mut launched = fixture.launch_ok();

    assert_loaded(&launched);
    let settings = &launched.app.settings;
    assert!(settings.main_events);
    assert_eq!(settings.heartbeat_minutes.get(), 15);
    assert!(!settings.main_session, "the older settings are kept");
    assert!(!settings.bell_enabled);
    assert_eq!(settings.session_limit.get(), 7);
    assert_eq!(launched.app.projects.projects.len(), 2);
    assert_eq!(launched.app.sessions.sessions.len(), 2);
    assert!(!fixture.damaged_path("").exists());
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);

    send(&mut launched, common::key('f'));
    let written = parsed(&fixture.state_file());
    assert_eq!(written["version"], 17);
    assert_eq!(written["settings"]["main_events"], true);
    assert_eq!(written["settings"]["heartbeat_minutes"], 15);
    assert_eq!(written["settings"]["main_session"], false);
    assert_eq!(written["settings"]["session_limit"], 7);
    assert_eq!(written["projects"].as_array().unwrap().len(), 2);
    assert_eq!(written["sessions"].as_array().unwrap().len(), 2);
}

// ---- version 17 (026): `next_session` and `previous_session`, `contracts/state-format.md` ----

/// A version-16 file opens with both switch keys at their defaults and the load writes nothing;
/// the first change writes version 17 with both keys and every other binding kept.
#[test]
fn v16_file_migrates_with_the_switch_key_defaults() {
    let fixture = Fixture::new();
    fixture.create_dir();
    fixture.live(&[1]);
    let sessions = [(1, 1, "alpha", "working", Some(1_797_239_300), None)];
    let text = common::state_json_v16(2, &[V4_API], 2, &sessions, false, true).replacen(
        "\"stop\": [\n        \"S\"",
        "\"stop\": [\n        \"Z\"",
        1,
    );
    assert!(!text.contains("\"next_session\""));
    assert!(!text.contains("\"previous_session\""));
    fs::write(fixture.state_file(), &text).unwrap();

    let mut launched = fixture.launch_ok();

    assert_loaded(&launched);
    let keys = launched.app.settings.key_bindings.host_keys();
    assert_eq!(keys.detach.describe(), "Ctrl+]");
    assert_eq!(keys.next.describe(), "Alt+.");
    assert_eq!(keys.previous.describe(), "Alt+,");
    assert_eq!(
        launched
            .app
            .settings
            .key_bindings
            .keys_of(oxherd::ui::keys::Action::Stop)
            .describe(),
        "Z"
    );
    assert!(!fixture.damaged_path("").exists());
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);

    send(&mut launched, common::key('f'));
    let written = parsed(&fixture.state_file());
    assert_eq!(written["version"], 17);
    let bindings = &written["settings"]["key_bindings"];
    assert_eq!(bindings["next_session"], serde_json::json!(["Alt+."]));
    assert_eq!(bindings["previous_session"], serde_json::json!(["Alt+,"]));
    assert_eq!(bindings["stop"], serde_json::json!(["Z"]));
    assert_eq!(written["projects"].as_array().unwrap().len(), 1);
    assert_eq!(written["sessions"].as_array().unwrap().len(), 1);
}

/// A version-16 file whose Detach key is `Alt+.` gives Next session the next free key of its list,
/// `Alt+>`, and keeps `Alt+,` for Previous session; the load writes nothing.
#[test]
fn v16_file_with_detach_on_alt_dot_moves_next_session_to_its_fallback() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let text = common::state_json_v16(1, &[], 1, &[], true, true).replacen(
        "\"detach\": [\n        \"Ctrl+]\"",
        "\"detach\": [\n        \"Alt+.\"",
        1,
    );
    assert!(text.contains("\"Alt+.\""));
    fs::write(fixture.state_file(), &text).unwrap();

    let launched = fixture.launch_ok();

    assert_loaded(&launched);
    let keys = launched.app.settings.key_bindings.host_keys();
    assert_eq!(keys.detach.describe(), "Alt+.");
    assert_eq!(keys.next.describe(), "Alt+>");
    assert_eq!(keys.previous.describe(), "Alt+,");
    assert!(!fixture.damaged_path("").exists());
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
}

/// A `heartbeat_minutes` that is not a whole number from 0 to 1440 loads as 15 in any version,
/// keeps the rest of the file, gives no notice, and writes nothing.
#[test]
fn an_invalid_heartbeat_loads_fifteen_with_no_notice() {
    for raw in ["2000", "-1", "\"15\"", "1.5"] {
        let text = state_json_v17(2, &[V4_API], 1, &[], false).replacen(
            "\"heartbeat_minutes\": 15",
            &format!("\"heartbeat_minutes\": {raw}"),
            1,
        );
        assert!(
            text.contains(&format!("\"heartbeat_minutes\": {raw}")),
            "{raw}"
        );
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), &text).unwrap();

        let launched = fixture.launch_ok();

        assert!(launched.app.notices.is_empty(), "{raw}");
        assert!(!fixture.damaged_path("").exists(), "{raw}");
        assert_eq!(launched.app.settings.heartbeat_minutes.get(), 15, "{raw}");
        assert!(!launched.app.settings.bell_enabled, "{raw}");
        assert_eq!(launched.app.projects.projects.len(), 1, "{raw}");
        assert_eq!(
            fs::read_to_string(fixture.state_file()).unwrap(),
            text,
            "{raw}"
        );
    }
}

/// A valid `heartbeat_minutes` of 0 and of 1440 loads as it is.
#[test]
fn a_valid_heartbeat_loads_as_it_is() {
    for (raw, minutes) in [("0", 0), ("1440", 1440), ("5", 5)] {
        let text = state_json_v17(2, &[V4_API], 1, &[], true).replacen(
            "\"heartbeat_minutes\": 15",
            &format!("\"heartbeat_minutes\": {raw}"),
            1,
        );
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), &text).unwrap();

        let launched = fixture.launch_ok();

        assert!(launched.app.notices.is_empty(), "{raw}");
        assert_eq!(launched.app.settings.heartbeat_minutes.get(), minutes);
        assert_eq!(
            fs::read_to_string(fixture.state_file()).unwrap(),
            text,
            "{raw}"
        );
    }
}

/// A version-18 file that holds both new keys is from a newer build: launch stops and the file is
/// left byte for byte.
#[test]
fn a_version_18_file_with_the_event_settings_is_newer() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let bytes = state_json_v17(2, &[V4_API], 1, &[], true).replacen(
        "\"version\": 17",
        "\"version\": 18",
        1,
    );
    assert!(bytes.contains("\"heartbeat_minutes\": 15"));
    fs::write(fixture.state_file(), &bytes).unwrap();

    let err = fixture.launch().unwrap_err();

    assert!(
        matches!(
            &err,
            LaunchError::StateFromNewerVersion {
                found: 18,
                supported: 17,
                ..
            }
        ),
        "{err:?}"
    );
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), bytes);
    assert!(!fixture.damaged_path("").exists());
}

#[test]
fn written_state_has_exactly_the_eleven_settings() {
    let fixture = Fixture::new();

    let mut launched = fixture.launch_ok();
    send(&mut launched, common::key('f'));

    for text in [
        DEFAULT_TEXT.to_string(),
        fs::read_to_string(fixture.state_file()).unwrap(),
    ] {
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let settings = value["settings"].as_object().unwrap();
        let mut keys: Vec<_> = settings.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "animation",
                "bell_enabled",
                "default_isolation",
                "default_tool",
                "heartbeat_minutes",
                "key_bindings",
                "main_events",
                "main_session",
                "mouse_enabled",
                "session_limit",
                "theme"
            ]
        );
        assert_eq!(settings["bell_enabled"], true);
        // The bell leaves nothing else behind: no last-bell time, interval, or attach state.
        assert_eq!(text.matches("bell").count(), 1, "{text}");
    }
}

// ---- version 7: pending prompts ----

/// The state loaded: no damaged-state notice. A session that is not Exited also makes launch ask
/// the fake tmux which agents run, and that answer is not a listing, so a host notice may show.
fn assert_loaded(launched: &Launched) {
    assert!(
        launched
            .app
            .notices
            .iter()
            .all(|notice| notice.kind != NoticeKind::DamagedState),
        "{:?}",
        launched.app.notices
    );
}

/// A version-7 file over `V4_API` with the sessions `(id, name, status, pending_prompt)`.
fn v7_text(sessions: &[(u64, &str, &str, Option<&str>)]) -> String {
    let next = sessions.iter().map(|row| row.0).max().unwrap_or(0) + 1;
    let rows: Vec<_> = sessions
        .iter()
        .map(|(id, name, status, prompt)| {
            (*id, 1, *name, *status, Some(1_797_239_300), None, *prompt)
        })
        .collect();
    common::state_json_v7_with_prompts(2, &[V4_API], next, &rows, true)
}

/// The version-17 text a fold of `V4_API` writes over the sessions of a version-7 file.
fn v7_text_folded(sessions: &[(u64, &str, &str, Option<&str>)]) -> String {
    common::as_v17(&common::as_v16(&common::as_v15(
        &common::as_v14(&common::as_v12(&common::as_v10(&common::as_v9(
            &v7_text(sessions).replacen("\"folded\": false", "\"folded\": true", 1),
        )))),
        true,
    )))
}

#[test]
fn v3_to_v6_load_without_pending_prompts_not_rewritten() {
    let version_3 = common::state_json_v3(2, &[V4_API], 2, &[(1, 1, "alpha", "working")]);
    let version_4 = common::state_json_v4(2, &[V4_API], 2, &[(1, 1, "alpha", "working", None)]);
    let session = [(1, 1, "alpha", "working", Some(1_797_239_300), None)];
    let version_5 = common::state_json_v5(2, &[V4_API], 2, &session);
    let version_6 = common::state_json_v6(2, &[V4_API], 2, &session, true);

    for (label, text) in [
        ("v3", version_3),
        ("v4", version_4),
        ("v5", version_5),
        ("v6", version_6),
    ] {
        assert!(!text.contains("pending_prompt"), "{label}");
        let fixture = Fixture::new();
        fixture.create_dir();
        fixture.live(&[1]);
        fs::write(fixture.state_file(), &text).unwrap();

        let mut launched = fixture.launch_ok();

        assert_loaded(&launched);
        let sessions = &launched.app.sessions.sessions;
        assert_eq!(sessions.len(), 1, "{label}");
        assert_eq!(sessions[0].pending_prompt, None, "{label}");
        assert_eq!(
            fs::read_to_string(fixture.state_file()).unwrap(),
            text,
            "{label}: not rewritten at load"
        );

        // The first change writes version 13, with `"pending_prompt": null` on the session.
        send(&mut launched, common::key('f'));
        let written: serde_json::Value = parsed(&fixture.state_file());
        assert_eq!(written["version"], 17, "{label}");
        assert!(
            written["sessions"][0]["pending_prompt"].is_null(),
            "{label}"
        );
        assert!(
            written["sessions"][0]
                .as_object()
                .unwrap()
                .contains_key("pending_prompt"),
            "{label}"
        );
    }
}

#[test]
fn v7_round_trips_pending_prompt() {
    let fixture = Fixture::new();
    fixture.create_dir();
    fixture.live(&[1, 2]);
    let rows = [
        (
            1,
            "alpha",
            "starting",
            Some("run the tests\n\tand fix what fails  "),
        ),
        (2, "beta", "working", None),
    ];
    let text = v7_text(&rows);
    assert!(text.contains("\"pending_prompt\": \"run the tests\\n\\tand fix what fails  \""));
    assert!(text.contains("\"pending_prompt\": null"));
    fs::write(fixture.state_file(), &text).unwrap();

    let mut launched = fixture.launch_ok();

    assert_loaded(&launched);
    let sessions = &launched.app.sessions.sessions;
    assert_eq!(
        sessions[0].pending_prompt.as_ref().map(|p| p.as_str()),
        Some("run the tests\n\tand fix what fails  ")
    );
    assert_eq!(sessions[1].pending_prompt, None);
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);

    // A write keeps the held prompt, byte for byte.
    send(&mut launched, common::key('f'));
    assert_eq!(
        fs::read_to_string(fixture.state_file()).unwrap(),
        v7_text_folded(&rows)
    );
}

#[test]
fn v7_missing_pending_prompt_is_damaged() {
    let valid = v7_text(&[(1, "alpha", "working", None)]);
    let text = valid.replacen("      \"pending_prompt\": null\n", "", 1);
    assert_ne!(text, valid);
    // The previous key now ends the object: drop its trailing comma.
    let text = text.replacen(
        "\"created_at\": 1797239288,",
        "\"created_at\": 1797239288",
        1,
    );
    assert_damaged_with(&text, "missing field `pending_prompt`");
}

#[test]
fn v7_pending_prompt_of_the_wrong_type_is_damaged_with_the_serde_error() {
    let valid = v7_text(&[(1, "alpha", "working", None)]);
    let text = valid.replacen("\"pending_prompt\": null", "\"pending_prompt\": 5", 1);
    assert_ne!(text, valid);
    assert_damaged_with(&text, "invalid type: integer `5`, expected a string");
}

#[test]
fn v7_invalid_pending_prompt_is_damaged() {
    let long = "x".repeat(50_001);
    for (prompt, reason) in [
        ("", "is empty"),
        (" \\n\\t", "is empty"),
        (long.as_str(), "is longer than 50000 characters"),
        ("sentinel\\u001b[31m", "contains a control character"),
        ("sentinel\\r\\nsentinel", "contains a control character"),
        ("sentinel\\n", "ends with a line break"),
    ] {
        // The prompt is written as JSON, so the escapes above reach the loader as the characters.
        let valid = v7_text(&[(1, "alpha", "working", None)]);
        let text = valid.replacen(
            "\"pending_prompt\": null",
            &format!("\"pending_prompt\": \"{prompt}\""),
            1,
        );
        assert_ne!(text, valid);
        let expected = format!("sessions[0]: \"pending_prompt\" {reason}");

        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), &text).unwrap();

        let launched = fixture.launch_ok();

        // Preserved aside, replaced by the default, and nothing sent: the prompt is lost.
        assert_eq!(fs::read_to_string(fixture.damaged_path("")).unwrap(), text);
        assert_eq!(
            fs::read_to_string(fixture.state_file()).unwrap(),
            DEFAULT_TEXT
        );
        let notices = &launched.app.notices;
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert_eq!(notices[0].kind, NoticeKind::DamagedState);
        assert!(
            notices[0].lines[1..]
                .iter()
                .any(|line| line.starts_with(&expected)),
            "{:?} should start with {expected:?}",
            notices[0].lines
        );
        assert!(
            notices[0]
                .lines
                .iter()
                .all(|line| !line.contains("sentinel")),
            "the reason never quotes the prompt: {:?}",
            notices[0].lines
        );
        // Nothing is held, so nothing can be sent: the prompt in the damaged copy is lost.
        assert!(launched.app.sessions.sessions.is_empty());
    }
}

#[test]
fn v7_exited_with_prompt_drops_it() {
    let fixture = Fixture::new();
    fixture.create_dir();
    fixture.live(&[2]);
    let text = v7_text(&[
        (1, "alpha", "exited", Some("never delivered")),
        (2, "beta", "working", Some("kept")),
    ]);
    fs::write(fixture.state_file(), &text).unwrap();

    let mut launched = fixture.launch_ok();

    // Valid, not damaged: the leftover is dropped in memory and the file is untouched until a write.
    assert_loaded(&launched);
    let sessions = &launched.app.sessions.sessions;
    assert_eq!(sessions[0].pending_prompt, None);
    assert_eq!(
        sessions[1].pending_prompt.as_ref().map(|p| p.as_str()),
        Some("kept")
    );
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
    assert!(!fixture.damaged_path("").exists());

    // The next write removes it from the file.
    send(&mut launched, common::key('f'));
    assert_eq!(
        fs::read_to_string(fixture.state_file()).unwrap(),
        v7_text_folded(&[
            (1, "alpha", "exited", None),
            (2, "beta", "working", Some("kept")),
        ])
    );
}

/// A version-8 file with one Exited session of `tool`: the version-7 fixture with two edits.
fn v8_with_tool(tool: &str) -> String {
    let text = common::state_json_v7(
        2,
        &[(1, "api", "/home/dev/code/api", true, false)],
        2,
        &[(1, 1, "fix-login", "exited", None, None)],
        true,
    );
    assert!(text.contains("\"tool\": \"claude\""));
    text.replacen("\"version\": 7", "\"version\": 8", 1)
        .replacen("\"tool\": \"claude\"", &format!("\"tool\": \"{tool}\""), 1)
}

#[test]
fn v8_antigravity_round_trips() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let text = v8_with_tool("antigravity");
    fs::write(fixture.state_file(), &text).unwrap();

    let mut launched = fixture.launch_ok();

    assert_loaded(&launched);
    let sessions = &launched.app.sessions.sessions;
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].tool, oxherd::sessions::ToolId::Antigravity);
    // Valid and untouched at load; the first change writes the session back as it was.
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
    send(&mut launched, common::key('f'));
    let written = parsed(&fixture.state_file());
    assert_eq!(written["version"], 17);
    assert_eq!(written["sessions"][0]["tool"], "antigravity");
    assert!(!fixture.damaged_path("").exists());
}

#[test]
fn v8_unknown_tool_is_damaged() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let text = v8_with_tool("codex");
    fs::write(fixture.state_file(), &text).unwrap();

    let launched = fixture.launch_ok();

    assert_eq!(fs::read_to_string(fixture.damaged_path("")).unwrap(), text);
    let notice = &launched.app.notices[0];
    assert_eq!(notice.kind, NoticeKind::DamagedState);
    assert_eq!(
        notice.lines[1],
        "sessions[0]: \"tool\" \"codex\" is not a supported tool"
    );
    assert!(launched.app.sessions.sessions.is_empty());
}

// ---- version 9: theme, default tool, default isolation, session limit ----

fn v9_settings() -> serde_json::Value {
    serde_json::json!({
        "theme": "light",
        "bell_enabled": true,
        "default_tool": "claude",
        "default_isolation": true,
        "session_limit": 25
    })
}

/// Every damaged row of contracts/state-store.md §2 for version 9: the file is kept aside whole,
/// defaults are written, and the notice carries the reason.
#[test]
fn v9_damaged_settings_are_kept_aside_with_the_exact_reason() {
    let with = |field: &str, value: serde_json::Value| {
        let mut settings = v9_settings();
        settings[field] = value;
        settings
    };
    let without = |field: &str| {
        let mut settings = v9_settings();
        settings.as_object_mut().unwrap().remove(field);
        settings
    };
    let mut cases = vec![
        (
            "no settings".to_string(),
            None,
            "missing field `settings`".to_string(),
        ),
        (
            "theme unknown".to_string(),
            Some(with("theme", serde_json::json!("solarized"))),
            "settings: \"theme\" \"solarized\" is not light, dark, or system".to_string(),
        ),
        (
            "default_tool unknown".to_string(),
            Some(with("default_tool", serde_json::json!("gemini"))),
            "settings: \"default_tool\" \"gemini\" is not a supported tool".to_string(),
        ),
        (
            "session_limit zero".to_string(),
            Some(with("session_limit", serde_json::json!(0))),
            "settings: \"session_limit\" 0 is not between 1 and 9999".to_string(),
        ),
        (
            "session_limit above 9999".to_string(),
            Some(with("session_limit", serde_json::json!(10000))),
            "settings: \"session_limit\" 10000 is not between 1 and 9999".to_string(),
        ),
        (
            "theme wrong type".to_string(),
            Some(with("theme", serde_json::json!(true))),
            "invalid type: boolean `true`, expected a string".to_string(),
        ),
        (
            "bell_enabled wrong type".to_string(),
            Some(with("bell_enabled", serde_json::json!("yes"))),
            "invalid type: string \"yes\", expected a boolean".to_string(),
        ),
        (
            "default_tool wrong type".to_string(),
            Some(with("default_tool", serde_json::json!(5))),
            "invalid type: integer `5`, expected a string".to_string(),
        ),
        (
            "default_isolation wrong type".to_string(),
            Some(with("default_isolation", serde_json::json!(1))),
            "invalid type: integer `1`, expected a boolean".to_string(),
        ),
        (
            "session_limit wrong type".to_string(),
            Some(with("session_limit", serde_json::json!("10"))),
            "invalid type: string \"10\", expected u64".to_string(),
        ),
    ];
    for field in [
        "theme",
        "bell_enabled",
        "default_tool",
        "default_isolation",
        "session_limit",
    ] {
        cases.push((
            format!("{field} absent"),
            Some(without(field)),
            format!("missing field `{field}`"),
        ));
    }
    for (label, settings, reason) in cases {
        let text = common::state_json_with_raw_settings(9, settings);
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), &text).unwrap();

        let launched = fixture.launch_ok();

        assert_eq!(
            fs::read_to_string(fixture.damaged_path("")).unwrap(),
            text,
            "{label}: copy kept aside"
        );
        assert_eq!(
            fs::read_to_string(fixture.state_file()).unwrap(),
            DEFAULT_TEXT,
            "{label}: defaults loaded"
        );
        let notices = &launched.app.notices;
        assert_eq!(notices.len(), 1, "{label}: {notices:?}");
        assert_eq!(notices[0].kind, NoticeKind::DamagedState, "{label}");
        assert!(
            notices[0].lines[1..]
                .iter()
                .any(|line| line.starts_with(&reason)),
            "{label}: {:?} should start with {reason:?}",
            notices[0].lines
        );
    }
}

#[test]
fn v9_valid_settings_load_and_are_not_rewritten() {
    let text = common::state_json_with_raw_settings(9, Some(v9_settings()));
    let fixture = Fixture::new();
    fixture.create_dir();
    fs::write(fixture.state_file(), &text).unwrap();

    let launched = fixture.launch_ok();

    assert!(
        launched.app.notices.is_empty(),
        "{:?}",
        launched.app.notices
    );
    let settings = launched.app.settings;
    assert_eq!(settings.theme.as_str(), "light");
    assert_eq!(
        settings.default_tool,
        Some(oxherd::sessions::ToolId::ClaudeCode)
    );
    assert_eq!(settings.session_limit.get(), 25);
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
    assert!(!fixture.damaged_path("").exists());
}

/// A file of version 6 to 8 with `bell_enabled: false` loads with the four newer settings at their
/// defaults and stays byte for byte as it was; the first change writes all seven at version 13.
#[test]
fn v6_to_v8_files_load_with_four_defaults_and_are_not_rewritten() {
    let api = (1, "api", "/home/dev/code/api", true, false);
    let session = [(1, 1, "alpha", "exited", Some(1_797_239_300), None)];
    for (version, text) in [
        (6, common::state_json_v6(2, &[api], 2, &session, false)),
        (7, common::state_json_v7(2, &[api], 2, &session, false)),
        (8, common::state_json_v8(2, &[api], 2, &session, false)),
    ] {
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), &text).unwrap();

        let mut launched = fixture.launch_ok();

        assert_loaded(&launched);
        let settings = launched.app.settings;
        assert!(!settings.bell_enabled, "v{version}");
        assert_eq!(
            settings,
            oxherd::settings::Settings {
                bell_enabled: false,
                ..oxherd::settings::Settings::default()
            },
            "v{version}"
        );
        assert_eq!(
            fs::read_to_string(fixture.state_file()).unwrap(),
            text,
            "v{version}: not rewritten at load"
        );

        send(&mut launched, common::key('f'));
        let written = parsed(&fixture.state_file());
        assert_eq!(written["version"], 17, "v{version}");
        assert_eq!(
            written["settings"],
            serde_json::json!({
                "theme": "system",
                "mouse_enabled": true,
                "bell_enabled": false,
                "animation": true,
                "default_tool": null,
                "default_isolation": true,
                "session_limit": 10,
                "main_session": true,
                "main_events": true,
                "heartbeat_minutes": 15,
                "key_bindings": common::default_key_bindings_value()
            }),
            "v{version}"
        );
    }
}

// ---- version 10: mouse_enabled ----

fn v10_settings() -> serde_json::Value {
    serde_json::json!({
        "theme": "light",
        "mouse_enabled": false,
        "bell_enabled": true,
        "default_tool": "claude",
        "default_isolation": true,
        "session_limit": 25
    })
}

/// contracts/state-store.md §2: a version-9 file with all five fields loads with the mouse on and
/// its five values, and stays byte for byte as it was.
#[test]
fn v9_with_all_five_fields_loads_with_mouse_on_and_is_not_rewritten() {
    let text = common::state_json_with_raw_settings(9, Some(v9_settings()));
    let fixture = Fixture::new();
    fixture.create_dir();
    fs::write(fixture.state_file(), &text).unwrap();

    let launched = fixture.launch_ok();

    assert!(
        launched.app.notices.is_empty(),
        "{:?}",
        launched.app.notices
    );
    let settings = launched.app.settings;
    assert!(settings.mouse_enabled);
    assert_eq!(settings.theme.as_str(), "light");
    assert_eq!(settings.session_limit.get(), 25);
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
    assert!(!fixture.damaged_path("").exists());
}

/// A version-9 file cannot hold `mouse_enabled`: one inside it is replaced by the default.
#[test]
fn a_mouse_enabled_inside_a_v9_file_loads_as_on() {
    let mut settings = v9_settings();
    settings["mouse_enabled"] = serde_json::json!(false);
    let text = common::state_json_with_raw_settings(9, Some(settings));
    let fixture = Fixture::new();
    fixture.create_dir();
    fs::write(fixture.state_file(), &text).unwrap();

    let launched = fixture.launch_ok();

    assert!(launched.app.settings.mouse_enabled);
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
}

/// A version-9 file lacking a field stays damaged with the same message as before.
#[test]
fn v9_lacking_session_limit_stays_damaged() {
    let mut settings = v9_settings();
    settings.as_object_mut().unwrap().remove("session_limit");
    let text = common::state_json_with_raw_settings(9, Some(settings));
    let fixture = Fixture::new();
    fixture.create_dir();
    fs::write(fixture.state_file(), &text).unwrap();

    let launched = fixture.launch_ok();

    assert_eq!(fs::read_to_string(fixture.damaged_path("")).unwrap(), text);
    let notices = &launched.app.notices;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].kind, NoticeKind::DamagedState);
    assert!(
        notices[0].lines[1..]
            .iter()
            .any(|line| line.starts_with("missing field `session_limit`")),
        "{:?}",
        notices[0].lines
    );
}

#[test]
fn v10_with_mouse_off_loads_and_is_not_rewritten() {
    let text = common::state_json_with_raw_settings(10, Some(v10_settings()));
    let fixture = Fixture::new();
    fixture.create_dir();
    fs::write(fixture.state_file(), &text).unwrap();

    let launched = fixture.launch_ok();

    assert!(
        launched.app.notices.is_empty(),
        "{:?}",
        launched.app.notices
    );
    assert!(!launched.app.settings.mouse_enabled);
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
    assert!(!fixture.damaged_path("").exists());
}

/// A version-10 file without `mouse_enabled`, or with one that is not a boolean, is damaged: the
/// file is kept aside whole, defaults are written, and the notice carries the serde error.
#[test]
fn v10_damaged_mouse_enabled_is_kept_aside_with_the_exact_reason() {
    let without = {
        let mut settings = v10_settings();
        settings.as_object_mut().unwrap().remove("mouse_enabled");
        settings
    };
    let wrong_type = {
        let mut settings = v10_settings();
        settings["mouse_enabled"] = serde_json::json!("no");
        settings
    };
    for (label, settings, reason) in [
        ("absent", without, "missing field `mouse_enabled`"),
        (
            "wrong type",
            wrong_type,
            "invalid type: string \"no\", expected a boolean",
        ),
    ] {
        let text = common::state_json_with_raw_settings(10, Some(settings));
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), &text).unwrap();

        let launched = fixture.launch_ok();

        assert_eq!(
            fs::read_to_string(fixture.damaged_path("")).unwrap(),
            text,
            "{label}: copy kept aside"
        );
        assert_eq!(
            fs::read_to_string(fixture.state_file()).unwrap(),
            DEFAULT_TEXT,
            "{label}: defaults loaded"
        );
        let notices = &launched.app.notices;
        assert_eq!(notices.len(), 1, "{label}: {notices:?}");
        assert_eq!(notices[0].kind, NoticeKind::DamagedState, "{label}");
        assert!(
            notices[0].lines[1..]
                .iter()
                .any(|line| line.starts_with(reason)),
            "{label}: {:?} should start with {reason:?}",
            notices[0].lines
        );
    }
}

// ---- version 11 and 12: key_bindings ----

/// A version-12 file whose `key_bindings` is the default object with `edit` applied.
fn v12_text_with(edit: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut bindings = common::default_key_bindings_value();
    edit(&mut bindings);
    let mut value: serde_json::Value = serde_json::from_str(DEFAULT_TEXT).unwrap();
    value["settings"]["key_bindings"] = bindings;
    serde_json::to_string_pretty(&value).unwrap() + "\n"
}

/// contracts/state-store.md §1: a write holds the full set of eighteen, and a non-default set
/// loads back and is written back byte for byte.
#[test]
fn v12_round_trips_a_non_default_set_byte_for_byte() {
    let text = v12_text_with(|bindings| {
        bindings["stop"] = serde_json::json!(["Z"]);
        bindings["detach"] = serde_json::json!(["Alt+d"]);
        bindings["move_up"] = serde_json::json!(["u"]);
    });
    let fixture = Fixture::new();
    fixture.create_dir();
    fs::write(fixture.state_file(), &text).unwrap();

    let mut launched = fixture.launch_ok();

    assert!(
        launched.app.notices.is_empty(),
        "{:?}",
        launched.app.notices
    );
    let keys = launched.app.settings.key_bindings;
    assert_eq!(keys.detach().describe(), "Alt+d");
    assert_eq!(keys.keys_of(oxherd::ui::keys::Action::Stop).describe(), "Z");
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);

    // The first change writes the same set again, with all eighteen entries.
    send(&mut launched, common::key('f'));
    let written = parsed(&fixture.state_file());
    assert_eq!(written["version"], 17);
    let bindings = written["settings"]["key_bindings"].as_object().unwrap();
    assert_eq!(bindings.len(), 18);
    assert_eq!(bindings["stop"], serde_json::json!(["Z"]));
    assert_eq!(bindings["detach"], serde_json::json!(["Alt+d"]));
    assert_eq!(bindings["move_up"], serde_json::json!(["u"]));
    assert_eq!(bindings["move_down"], serde_json::json!(["Down", "j"]));
}

/// contracts/state-store.md §2: a version-10 file with all six fields loads with the default
/// bindings and stays byte for byte as it was.
#[test]
fn v10_with_all_fields_loads_with_default_bindings_and_is_not_rewritten() {
    let text = common::state_json_with_raw_settings(10, Some(v10_settings()));
    let fixture = Fixture::new();
    fixture.create_dir();
    fs::write(fixture.state_file(), &text).unwrap();

    let launched = fixture.launch_ok();

    assert!(
        launched.app.notices.is_empty(),
        "{:?}",
        launched.app.notices
    );
    let settings = launched.app.settings;
    assert_eq!(
        settings.key_bindings,
        oxherd::ui::keys::KeyBindings::default()
    );
    assert!(!settings.mouse_enabled);
    assert_eq!(settings.session_limit.get(), 25);
    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
    assert!(!fixture.damaged_path("").exists());
}

/// A version-11 file without `key_bindings` is damaged: kept aside whole, defaults loaded, and the
/// notice carries the serde error.
#[test]
fn v11_without_key_bindings_is_kept_aside_with_the_exact_reason() {
    let mut settings = v10_settings();
    settings["session_limit"] = serde_json::json!(10);
    let text = common::state_json_with_raw_settings(11, Some(settings));
    let fixture = Fixture::new();
    fixture.create_dir();
    fs::write(fixture.state_file(), &text).unwrap();

    let launched = fixture.launch_ok();

    assert_eq!(fs::read_to_string(fixture.damaged_path("")).unwrap(), text);
    assert_eq!(
        fs::read_to_string(fixture.state_file()).unwrap(),
        DEFAULT_TEXT
    );
    let notices = &launched.app.notices;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].kind, NoticeKind::DamagedState);
    assert!(
        notices[0].lines[1..]
            .iter()
            .any(|line| line.starts_with("missing field `key_bindings`")),
        "{:?}",
        notices[0].lines
    );
}

/// contracts/state-store.md §3 rule 7: two actions on one key is a damaged file; nothing of it is
/// applied and the defaults are loaded.
#[test]
fn v12_with_two_actions_on_one_key_is_kept_aside_with_the_exact_reason() {
    let text = v12_text_with(|bindings| bindings["fold"] = serde_json::json!(["q"]));
    let fixture = Fixture::new();
    fixture.create_dir();
    fs::write(fixture.state_file(), &text).unwrap();

    let launched = fixture.launch_ok();

    assert_eq!(fs::read_to_string(fixture.damaged_path("")).unwrap(), text);
    assert_eq!(
        fs::read_to_string(fixture.state_file()).unwrap(),
        DEFAULT_TEXT
    );
    assert_eq!(
        launched.app.settings.key_bindings,
        oxherd::ui::keys::KeyBindings::default()
    );
    let notices = &launched.app.notices;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].kind, NoticeKind::DamagedState);
    assert!(
        notices[0].lines[1..].iter().any(|line| {
            line.starts_with("settings.key_bindings: \"q\" is on both \"fold\" and \"quit\"")
        }),
        "{:?}",
        notices[0].lines
    );
}

// ---- feature 019, US4: everything of oxherd's own under `~/.oxherd` ----

const LEGACY_BYTES: &[u8] = b"{\"version\":1}";

impl Fixture {
    /// The old default state folder under the temp home: `$HOME/.local/state/oxherd` on Linux,
    /// `$HOME/Library/Application Support/oxherd` on macOS.
    fn legacy_dir(&self) -> PathBuf {
        if cfg!(target_os = "macos") {
            self._env.home().join("Library/Application Support/oxherd")
        } else {
            self._env.home().join(".local/state/oxherd")
        }
    }

    /// An old `state.json` with `bytes` in `dir`.
    fn plant_legacy(&self, dir: &std::path::Path, bytes: &[u8]) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("state.json"), bytes).unwrap();
    }
}

#[test]
fn fresh_home_writes_only_under_home_oxherd() {
    let fixture = Fixture::new();
    let home = fixture._env.home();

    let launched = fixture.launch_ok();

    assert_eq!(fixture.mode(&home.join(".oxherd")), 0o700);
    assert_eq!(fixture.mode(&fixture.dir), 0o700);
    assert_eq!(fixture.mode(&fixture.state_file()), 0o600);
    assert_eq!(fixture.mode(&fixture.dir.join("oxherd.lock")), 0o600);
    assert!(!home.join(".oxherd/worktrees").exists());
    assert!(!home.join(".local").exists());
    assert!(!home.join("Library").exists());
    let top: Vec<_> = fs::read_dir(&home)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(top, [".oxherd"]);
    drop(launched);
}

#[test]
fn old_state_is_copied_and_loaded() {
    // Default location, and on Linux `XDG_STATE_HOME` as the old rules read it (macOS ignores it).
    let xdg_cases: &[bool] = if cfg!(target_os = "macos") {
        &[false]
    } else {
        &[false, true]
    };
    for &use_xdg in xdg_cases {
        let mut fixture = Fixture::new();
        let old = if use_xdg {
            let xdg = fixture._env.root().join("xdg-state");
            fixture.launch_env.xdg_state_home = Some(xdg.clone().into_os_string());
            xdg.join("oxherd")
        } else {
            fixture.legacy_dir()
        };
        let text = common::state_json(2, &[(1, "app", "/work/app", false, true)]);
        fixture.plant_legacy(&old, text.as_bytes());

        let launched = fixture.launch_ok();

        assert_eq!(fs::read(fixture.state_file()).unwrap(), text.as_bytes());
        assert_eq!(fixture.mode(&fixture.state_file()), 0o600);
        assert!(
            launched.app.notices.is_empty(),
            "{:?}",
            launched.app.notices
        );
        assert_eq!(launched.app.projects.projects.len(), 1, "xdg: {use_xdg}");
    }
}

#[test]
fn old_state_bytes_are_unchanged() {
    let fixture = Fixture::new();
    let old = fixture.legacy_dir();
    fixture.plant_legacy(&old, LEGACY_BYTES);
    for name in ["activity.log", "oxherd.lock"] {
        fs::write(old.join(name), name).unwrap();
    }
    let before = snapshot_dir(&old);

    let launched = fixture.launch_ok();
    drop(launched);

    assert_eq!(snapshot_dir(&old), before);
    assert_eq!(fs::read(fixture.state_file()).unwrap(), LEGACY_BYTES);
    // Only the state moved over.
    assert!(!fixture.dir.join("activity.log").exists());
}

#[test]
fn new_state_wins_and_old_is_not_read() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let text = common::state_json(2, &[(1, "new", "/work/new", false, false)]);
    fs::write(fixture.state_file(), &text).unwrap();
    // A damaged old file would raise a notice or fail the launch if it were read.
    let old = fixture.legacy_dir();
    fixture.plant_legacy(&old, b"not json at all");
    let before = snapshot_dir(&old);

    let launched = fixture.launch_ok();

    assert_eq!(fs::read_to_string(fixture.state_file()).unwrap(), text);
    assert!(
        launched.app.notices.is_empty(),
        "{:?}",
        launched.app.notices
    );
    assert_eq!(launched.app.projects.projects.len(), 1);
    assert_eq!(snapshot_dir(&old), before);
}

#[test]
fn held_guard_copies_nothing() {
    let fixture = Fixture::new();
    fixture.create_dir();
    let held = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(fixture.dir.join("oxherd.lock"))
        .unwrap();
    held.try_lock().unwrap();
    fixture.plant_legacy(&fixture.legacy_dir(), LEGACY_BYTES);

    let result = fixture.launch();

    assert!(
        matches!(result, Err(LaunchError::AlreadyRunning { .. })),
        "{:?}",
        result.err()
    );
    assert!(!fixture.state_file().exists());
    assert!(!fixture.dir.join("state.json.tmp").exists());
}

#[test]
fn xdg_state_home_is_ignored_for_the_new_location() {
    let mut fixture = Fixture::new();
    let xdg = fixture._env.root().join("xdg-state");
    fixture.launch_env.xdg_state_home = Some(xdg.clone().into_os_string());

    let launched = fixture.launch_ok();

    assert!(fixture.state_file().exists());
    assert!(!xdg.exists(), "nothing is written below XDG_STATE_HOME");
    assert_eq!(launched.location.dir, fixture.dir);
}
