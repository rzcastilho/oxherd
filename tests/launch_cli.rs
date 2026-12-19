#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The built binary with piped stdio: every launch failure ends with exit 1, nothing on
//! standard output, and the texts of contracts/cli.md on standard error.

mod common;

use std::fs::{self, File};
use std::path::PathBuf;

use common::{BinaryRun, TempEnv, launch_in_process, run_command, snapshot_dir};

#[test]
fn without_an_interactive_terminal_launch_stops_with_the_three_part_message() {
    let env = TempEnv::new();
    env.fake_tmux_ok();

    let run = env.run_binary();

    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    let lines: Vec<&str> = run.stderr.lines().collect();
    assert_eq!(lines[0], "error: oxherd needs an interactive terminal");
    assert!(lines[1].starts_with("unchanged: "), "{lines:?}");
    assert!(lines[2].starts_with("next: "), "{lines:?}");
    assert_eq!(lines[3], "detail:");
    assert_eq!(
        &lines[4..],
        [
            "standard input is not a terminal",
            "standard output is not a terminal"
        ]
    );
    // The terminal was never put into raw mode: no escape sequence reached the output streams.
    assert!(!run.stderr.contains('\u{1b}'), "{:?}", run.stderr);
}

/// FR-001, US5-1: no arguments is the launch of feature 001, unchanged.
#[test]
fn a_launch_with_no_arguments_still_launches() {
    let env = TempEnv::new();
    env.fake_tmux_ok();

    let run = env.run_with_args(&[]);

    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    assert!(
        run.stderr
            .starts_with("error: oxherd needs an interactive terminal\n"),
        "{:?}",
        run.stderr
    );
}

/// US5-2: an unknown argument prints the usage text, exits 1 and does not launch.
#[test]
fn an_unknown_argument_prints_usage_and_does_not_launch() {
    let env = TempEnv::new();
    env.fake_tmux_ok();
    let before = snapshot_dir(&env.home());

    let run = env.run_with_args(&["foo"]);

    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, oxherd::control::args::USAGE);
    assert_eq!(snapshot_dir(&env.home()), before, "the disk was touched");
}

/// 025 C-17: `--version` prints the package version, needs no `HOME`, and touches nothing.
#[test]
fn version_prints_the_package_version_and_touches_nothing() {
    let env = TempEnv::new();
    let before = snapshot_dir(&env.home());
    let mut command = env.binary_command();
    command.env_remove("HOME").arg("--version");

    let run = run_command(command);

    assert_eq!(run.code(), Some(0), "stderr: {}", run.stderr);
    assert_eq!(
        run.stdout,
        format!("oxherd {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(run.stderr, "");
    assert_eq!(snapshot_dir(&env.home()), before, "the disk was touched");
}

// ---- step 1: the session host probe (US2) ----

const HOST_UNCHANGED: &str = "saved state was left unchanged";
const HOST_NEXT: &str = "install tmux, check that \"tmux -V\" works, then run oxherd again";

/// Asserts the contract shape of a step-1 failure: exit 1, empty stdout, the three lines in
/// order, and `detail:` followed by exactly `detail` (or no detail at all).
fn assert_host_failure(run: &BinaryRun, error: &str, detail: Option<&str>) {
    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    let mut expected = format!("error: {error}\nunchanged: {HOST_UNCHANGED}\nnext: {HOST_NEXT}\n");
    if let Some(detail) = detail {
        expected.push_str(&format!("detail:\n{detail}\n"));
    }
    assert_eq!(run.stderr, expected);
}

/// Runs the binary and asserts that the home directory is byte-identical afterwards (SC-004).
fn run_leaving_home_untouched(env: &TempEnv) -> BinaryRun {
    let before = snapshot_dir(&env.home());
    let run = env.run_binary();
    assert_eq!(snapshot_dir(&env.home()), before, "the disk was touched");
    run
}

#[test]
fn tmux_absent_stops_launch_before_anything_touches_the_disk() {
    let env = TempEnv::new();

    let run = run_leaving_home_untouched(&env);

    assert_host_failure(&run, "tmux (the session host) was not found on PATH", None);
}

#[test]
fn tmux_that_is_not_executable_counts_as_not_found() {
    let env = TempEnv::new();
    env.fake_tmux_not_executable();

    let run = run_leaving_home_untouched(&env);

    assert_host_failure(&run, "tmux (the session host) was not found on PATH", None);
}

#[test]
fn tmux_with_a_bad_interpreter_reports_the_os_error() {
    let env = TempEnv::new();
    env.fake_tmux_bad_interpreter();
    // The OS refuses to run a script whose interpreter is missing with ENOENT.
    let os_error = std::io::Error::from_raw_os_error(2).to_string();

    let run = run_leaving_home_untouched(&env);

    assert_host_failure(
        &run,
        "tmux (the session host) could not be run",
        Some(&os_error),
    );
}

#[test]
fn tmux_failing_with_stderr_shows_it_verbatim() {
    let env = TempEnv::new();
    env.fake_tmux_failing("tmux: broken install");

    let run = run_leaving_home_untouched(&env);

    assert_host_failure(
        &run,
        "tmux (the session host) is not working: \"tmux -V\" exited with status 1",
        Some("tmux: broken install"),
    );
}

#[test]
fn tmux_failing_with_only_stdout_falls_back_to_it() {
    let env = TempEnv::new();
    env.fake_tmux_failing_stdout("nothing on stderr");

    let run = run_leaving_home_untouched(&env);

    assert_host_failure(
        &run,
        "tmux (the session host) is not working: \"tmux -V\" exited with status 1",
        Some("nothing on stderr"),
    );
}

#[test]
fn tmux_that_never_answers_times_out_without_detail() {
    let env = TempEnv::new();
    env.fake_tmux_slow();

    let run = run_leaving_home_untouched(&env);

    assert_host_failure(
        &run,
        "tmux (the session host) is not working: \"tmux -V\" did not finish within 2 seconds",
        None,
    );
}

/// US2 scenario 5: oxherd only ever runs `tmux -V`, or tmux in its own `-L oxherd` namespace.
#[test]
fn every_tmux_invocation_is_the_version_probe_or_in_the_oxherd_namespace() {
    let env = TempEnv::new();
    env.fake_tmux_ok();

    let run = env.run_binary();

    // The launch got past step 1 and stopped at step 4.
    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert!(
        run.stderr
            .starts_with("error: oxherd needs an interactive terminal")
    );
    let log = env.tmux_log_lines();
    assert!(!log.is_empty(), "tmux was never invoked");
    for line in &log {
        assert!(line == "-V" || line.starts_with("-L oxherd"), "{line:?}");
    }
}

// ---- step 3: the instance guard (US3) ----

/// The state directory the binary resolves for `env`: `$HOME/.oxherd/state`. The launch
/// environment sets no `XDG_STATE_HOME`.
fn state_dir(env: &TempEnv) -> PathBuf {
    common::state_dir(env)
}

#[test]
fn a_held_lock_stops_launch_with_the_already_running_message() {
    let env = TempEnv::new();
    env.fake_tmux_ok();
    let dir = state_dir(&env);
    fs::create_dir_all(&dir).unwrap();
    let lock_path = dir.join("oxherd.lock");
    let held = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .unwrap();
    held.try_lock().unwrap();
    let before = snapshot_dir(&dir);

    let run = env.run_binary();

    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    let lines: Vec<&str> = run.stderr.lines().collect();
    assert_eq!(
        lines[0],
        format!(
            "error: another oxherd is already running for this user (lock {})",
            lock_path.display()
        )
    );
    assert!(lines[1].starts_with("unchanged: "), "{lines:?}");
    assert!(lines[2].starts_with("next: "), "{lines:?}");
    assert_eq!(lines.len(), 3, "no detail expected: {lines:?}");
    // Step 3 neither reads nor writes `state.json`.
    assert!(!dir.join("state.json").exists());
    assert_eq!(snapshot_dir(&dir), before);
}

#[test]
fn a_leftover_lock_file_does_not_stop_launch_at_step_3() {
    let env = TempEnv::new();
    env.fake_tmux_ok();
    let dir = state_dir(&env);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("oxherd.lock"), b"").unwrap();

    let run = env.run_binary();

    // Past step 3, the launch stops at step 4 (piped stdio is not a terminal).
    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert!(
        run.stderr
            .starts_with("error: oxherd needs an interactive terminal"),
        "{}",
        run.stderr
    );
}

#[test]
fn a_directory_in_place_of_the_lock_file_is_a_guard_failure() {
    let env = TempEnv::new();
    env.fake_tmux_ok();
    let dir = state_dir(&env);
    fs::create_dir_all(&dir).unwrap();
    let lock_path = dir.join("oxherd.lock");
    fs::create_dir(&lock_path).unwrap();
    // Opening a directory read+write fails with EISDIR.
    let os_error = std::io::Error::from_raw_os_error(21).to_string();

    let run = env.run_binary();

    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    let lines: Vec<&str> = run.stderr.lines().collect();
    assert_eq!(
        lines[0],
        format!(
            "error: cannot check whether another oxherd is running (lock {})",
            lock_path.display()
        )
    );
    assert_eq!(lines[3], "detail:");
    assert_eq!(lines[4], os_error);
    assert!(!run.stderr.contains("already running"), "{}", run.stderr);
}

// ---- steps 2 to 4 and saved state (US4) ----

#[test]
fn stopping_at_step_4_leaves_a_private_directory_and_lock_and_no_state_file() {
    let env = TempEnv::new();
    env.fake_tmux_ok();
    let dir = state_dir(&env);

    let run = env.run_binary();

    // The interactive-terminal check is the message case of the first test in this file.
    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert!(
        run.stderr
            .starts_with("error: oxherd needs an interactive terminal"),
        "{}",
        run.stderr
    );
    assert_eq!(mode_of(&dir), 0o700);
    assert_eq!(mode_of(&dir.join("oxherd.lock")), 0o600);
    // Step 5 never ran: saved state was neither read nor created (FR-017a).
    assert!(!dir.join("state.json").exists());
    assert!(!dir.join("state.json.tmp").exists());
}

#[test]
fn stopping_at_step_4_does_not_read_a_damaged_state_file() {
    let env = TempEnv::new();
    env.fake_tmux_ok();
    let dir = state_dir(&env);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("state.json"), b"not json").unwrap();

    let run = env.run_binary();

    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert_eq!(fs::read(dir.join("state.json")).unwrap(), b"not json");
    let names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert!(
        names
            .iter()
            .all(|name| !name.to_string_lossy().contains("damaged")),
        "{names:?}"
    );
}

fn mode_of(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// Asserts the contract shape of a step-2 failure and returns the `detail:` lines.
fn assert_step_2_failure(run: &BinaryRun, error: &str, unchanged: &str, next: &str) -> Vec<String> {
    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert_eq!(run.stdout, "");
    assert!(!run.stderr.contains("panicked"), "{}", run.stderr);
    let lines: Vec<&str> = run.stderr.lines().collect();
    assert_eq!(lines[0], format!("error: {error}"));
    assert_eq!(lines[1], format!("unchanged: {unchanged}"));
    assert_eq!(lines[2], format!("next: {next}"));
    assert_eq!(lines[3], "detail:");
    lines[4..].iter().map(|line| line.to_string()).collect()
}

const UNDETERMINED_ERROR: &str = "cannot determine the oxherd folder ~/.oxherd";
const UNDETERMINED_UNCHANGED: &str = "nothing was created or changed";
const UNDETERMINED_NEXT: &str =
    "set HOME to your home directory (an absolute path), then run oxherd again";

#[test]
fn a_home_that_is_a_file_is_an_unusable_state_directory() {
    let env = TempEnv::new();
    env.fake_tmux_ok();
    let home = env.root().join("home-is-a-file");
    fs::write(&home, b"x").unwrap();
    let mut command = env.binary_command();
    command.env("HOME", &home);
    // Creating a directory below a regular file fails with ENOTDIR.
    let os_error = std::io::Error::from_raw_os_error(20).to_string();
    let dir = home.join(".oxherd");

    let run = common::run_command(command);

    let detail = assert_step_2_failure(
        &run,
        &format!("cannot use the oxherd folder {}", dir.display()),
        "nothing else was created or changed",
        "check that the directory can be created and written by your user, then run oxherd again",
    );
    assert_eq!(detail, [os_error]);
}

#[test]
fn a_relative_home_is_an_undetermined_state_directory() {
    let env = TempEnv::new();
    env.fake_tmux_ok();
    let mut command = env.binary_command();
    command.env("HOME", "relative/home");

    let run = common::run_command(command);

    let detail = assert_step_2_failure(
        &run,
        UNDETERMINED_ERROR,
        UNDETERMINED_UNCHANGED,
        UNDETERMINED_NEXT,
    );
    assert_eq!(detail, ["HOME is not an absolute path: relative/home"]);
}

#[test]
fn an_unset_home_is_an_undetermined_state_directory() {
    let env = TempEnv::new();
    env.fake_tmux_ok();
    let mut command = env.binary_command();
    command.env_remove("HOME");

    let run = common::run_command(command);

    let detail = assert_step_2_failure(
        &run,
        UNDETERMINED_ERROR,
        UNDETERMINED_UNCHANGED,
        UNDETERMINED_NEXT,
    );
    assert_eq!(detail, ["HOME is not set"]);
    // Nothing was created in the temp home either.
    assert_eq!(snapshot_dir(&env.home()).len(), 0);
}

/// Unset, empty, and relative `HOME` each name `HOME` in the message, exit 1, and create nothing.
#[test]
fn home_unset_message_names_home() {
    let cases: [(Option<&str>, &str); 3] = [
        (None, "HOME is not set"),
        (Some(""), "HOME is empty"),
        (Some("rel/home"), "HOME is not an absolute path: rel/home"),
    ];
    for (home, detail) in cases {
        let env = TempEnv::new();
        env.fake_tmux_ok();
        let mut command = env.binary_command();
        match home {
            Some(value) => command.env("HOME", value),
            None => command.env_remove("HOME"),
        };
        // `XDG_STATE_HOME` must not rescue the launch.
        command.env("XDG_STATE_HOME", env.xdg_state_home_value());

        let run = common::run_command(command);

        assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
        assert_eq!(run.stdout, "");
        assert!(
            run.stderr
                .starts_with("error: cannot determine the oxherd folder ~/.oxherd\n"),
            "{}",
            run.stderr
        );
        assert!(!run.stderr.contains("XDG_STATE_HOME"), "{}", run.stderr);
        let lines: Vec<&str> = run.stderr.lines().collect();
        assert_eq!(lines[3], "detail:");
        assert_eq!(lines[4], detail);
        assert_eq!(snapshot_dir(&env.home()).len(), 0, "{home:?}");
        assert!(!env.root().join("xdg-state").exists(), "{home:?}");
        assert!(!std::path::Path::new("rel").join("home").exists());
    }
}

/// The guard moved with the state: a second launch is refused by `$HOME/.oxherd/state/oxherd.lock`.
#[test]
fn second_launch_is_refused_by_guard_in_home_oxherd_state() {
    let env = TempEnv::new();
    env.fake_tmux_ok();
    let lock_path = env.home().join(".oxherd/state/oxherd.lock");
    fs::create_dir_all(lock_path.parent().unwrap()).unwrap();
    let held = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .unwrap();
    held.try_lock().unwrap();

    let run = env.run_binary();

    assert_eq!(run.code(), Some(1), "stderr: {}", run.stderr);
    assert_eq!(
        run.stderr.lines().next().unwrap(),
        format!(
            "error: another oxherd is already running for this user (lock {})",
            lock_path.display()
        )
    );
}

// ---- 004: git is only needed when a workspace is asked for ----

#[test]
fn missing_git_does_not_block_launch() {
    // The temp `PATH` of the rig holds a fake tmux and the fake agent tools, and no git.
    let env = TempEnv::new();
    let launch_dir = env.root().to_path_buf();

    let launched = launch_in_process(&env, &launch_dir);

    assert!(
        launched.app.notices.is_empty(),
        "{:?}",
        launched.app.notices
    );
    assert!(!launched.app.should_quit);
}
