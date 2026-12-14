#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Saved-state load and create at launch step 5, through `run_launch` in-process with an
//! "interactive" terminal probe and a fixed clock, so every damaged-copy name is known in advance.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use oxherd::clock::{FixedClock, format_utc_timestamp};
use oxherd::error::LaunchError;
use oxherd::launch::{FixedTerminalProbe, LaunchDeps, LaunchEnv, Launched, run_launch};
use oxherd::ui::{Dismiss, NoticeKind};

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
        env.fake_tool("antigravity");
        let launch_env = LaunchEnv {
            path: Some(env.path_value()),
            home: Some(env.home_value()),
            xdg_state_home: None,
        };
        let dir = if cfg!(target_os = "macos") {
            env.home().join("Library/Application Support/oxherd")
        } else {
            env.home().join(".local/state/oxherd")
        };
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

    fn state_file(&self) -> PathBuf {
        self.dir.join("state.json")
    }

    fn damaged_path(&self, suffix: &str) -> PathBuf {
        self.dir
            .join(format!("state.json.damaged-{FIXED_TIMESTAMP}{suffix}"))
    }

    fn launch(&self) -> Result<Launched, LaunchError> {
        run_launch(&self.launch_env, &self.deps())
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

fn parsed(path: &std::path::Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn first_launch_creates_a_private_directory_and_the_default_state() {
    let fixture = Fixture::new();

    let launched = fixture.launch_ok();

    assert_eq!(fixture.mode(&fixture.dir), 0o700);
    assert_eq!(fixture.mode(&fixture.state_file()), 0o600);
    // No credentials, prompts or tokens: exactly the version (FR-016, US4 scenario 6).
    assert_eq!(
        parsed(&fixture.state_file()),
        serde_json::json!({"version": 1})
    );
    assert_eq!(
        fs::read_to_string(fixture.state_file()).unwrap(),
        "{\n  \"version\": 1\n}\n"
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
            serde_json::json!({"version": 1}),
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
                "Saved state could not be read; defaults were loaded. Damaged copy kept at {}",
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
    assert_eq!(
        parsed(&fixture.state_file()),
        serde_json::json!({"version": 1})
    );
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
fn a_state_from_a_newer_version_stops_launch_and_is_left_alone() {
    for bytes in [&b"{\"version\":2}"[..], &b"{\"version\":99,\"x\":1}"[..]] {
        let fixture = Fixture::new();
        fixture.create_dir();
        fs::write(fixture.state_file(), bytes).unwrap();
        let before = snapshot_dir(&fixture.dir);

        let err = fixture.launch().unwrap_err();

        assert!(
            matches!(
                &err,
                LaunchError::StateFromNewerVersion { path, found, supported: 1 }
                    if *path == fixture.state_file() && [2, 99].contains(found)
            ),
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
    assert_eq!(
        parsed(&fixture.state_file()),
        serde_json::json!({"version": 1})
    );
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
