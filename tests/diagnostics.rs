#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The diagnostics report against a real throwaway tmux host (feature 015, quickstart §3). Each
//! test owns its hosts through `HostGuard`s, which kill every pane and the server on drop.

mod common;

use std::ffi::OsString;
use std::time::Duration;

use oxherd::diagnostics::{
    HostAvailability, HostEntry, MouseReporting, SessionCount, ThemeSignal, UnknownReason, gather,
    gather_host, host_lines,
};
use oxherd::launch::{FixedTerminalProbe, LaunchDeps, run_launch};
use oxherd::process::{StdForegroundRunner, StdProcessRunner};
use oxherd::session_host::{
    self, CreateRequest, Handle, Liveness, PathProbe, SessionGateway, TmuxGateway,
};
use oxherd::sessions::SessionId;
use oxherd::ui::keys::KeyBindings;
use oxherd::ui::theme::Theme;

use common::{HostGuard, TempEnv, launch_env, real_tmux, serialized, wait_until};

/// A real gateway on the private host of `guard`.
fn gateway(env: &TempEnv, guard: &HostGuard) -> TmuxGateway {
    TmuxGateway::new(
        Box::new(StdProcessRunner::new()),
        Box::new(StdForegroundRunner),
        real_tmux(),
        guard.socket().to_string(),
        vec![
            (OsString::from("PATH"), OsString::from("/usr/bin:/bin")),
            (OsString::from("HOME"), env.home_value()),
            (OsString::from("LANG"), OsString::from("C.UTF-8")),
        ],
        Duration::from_secs(5),
    )
}

/// The launch probe over the `PATH` of `env`, which holds the real tmux.
fn probe(env: &TempEnv) -> PathProbe {
    env.symlink_real_tmux();
    PathProbe::new(
        Box::new(StdProcessRunner::new()),
        Some(env.path_value()),
        session_host::PROBE_TIMEOUT,
    )
}

/// Starts `count` detached sessions on the host of `guard`, named `<prefix>-<n>`.
fn start_sessions(guard: &HostGuard, prefix: &str, count: usize) {
    for n in 0..count {
        guard.tmux(&[
            "new-session",
            "-d",
            "-s",
            &format!("{prefix}-{n}"),
            "-x",
            "80",
            "-y",
            "24",
            "/bin/sleep 300",
        ]);
    }
}

fn available_at(env: &TempEnv) -> HostAvailability {
    HostAvailability::Available(env.bin().join("tmux"))
}

#[test]
fn counts_sessions_on_the_private_socket() {
    let env = TempEnv::new();
    let guard = HostGuard::new();
    start_sessions(&guard, "oxherd", 3);

    let entry = gather_host(&probe(&env), &gateway(&env, &guard));

    assert_eq!(
        entry,
        HostEntry {
            availability: available_at(&env),
            count: SessionCount::Sessions(3),
        }
    );
    let tmux = env.bin().join("tmux");
    assert_eq!(
        host_lines(&entry),
        [
            format!("  availability: available at {}", tmux.display()),
            "  sessions: 3".to_string(),
        ]
    );
}

#[test]
fn no_server_reads_zero_no_server_running() {
    let env = TempEnv::new();
    let guard = HostGuard::new();
    start_sessions(&guard, "oxherd", 1);
    guard.tmux(&["kill-server"]);
    // `kill-server` returns before the server has gone: a listing in that window gets an error
    // that is not "no server", so wait until tmux itself reports no server.
    let host = gateway(&env, &guard);
    wait_until("the killed server to be gone", || {
        host.liveness() == Liveness::NoServer
    });

    let entry = gather_host(&probe(&env), &host);

    assert_eq!(entry.availability, available_at(&env));
    assert_eq!(entry.count, SessionCount::NoServer);
    assert_eq!(host_lines(&entry)[1], "  sessions: 0 (no server running)");
}

#[test]
fn sessions_on_another_socket_are_not_counted() {
    let env = TempEnv::new();
    let ours = HostGuard::new();
    let other = HostGuard::new();
    start_sessions(&ours, "oxherd", 1);
    start_sessions(&other, "elsewhere", 2);

    let entry = gather_host(&probe(&env), &gateway(&env, &ours));

    assert_eq!(entry.count, SessionCount::Sessions(1));
}

#[test]
fn a_host_that_is_not_on_the_path_reads_unknown_not_zero() {
    let env = TempEnv::new();
    let guard = HostGuard::new();
    start_sessions(&guard, "oxherd", 2);
    // `PATH` has no tmux, so the probe fails; the sessions are never listed.
    let missing = PathProbe::new(
        Box::new(StdProcessRunner::new()),
        Some(env.path_value()),
        session_host::PROBE_TIMEOUT,
    );

    let entry = gather_host(&missing, &gateway(&env, &guard));

    assert_eq!(
        entry,
        HostEntry {
            availability: HostAvailability::Unavailable(UnknownReason::NotFoundOnPath),
            count: SessionCount::Unknown(UnknownReason::NotFoundOnPath),
        }
    );
}

/// Quickstart scenario E (SC-005): an environment value the agent inherits and a line the agent
/// prints are both out of reach of the view.
#[test]
fn view_shows_no_env_values_or_agent_output() {
    const SECRET: &str = "sk-test-SECRET-123";
    const MARKER: &str = "MARKER-OUTPUT-42";

    let env = TempEnv::new();
    let guard = HostGuard::new();
    env.symlink_real_tmux();
    let tool = env.fake_tool_printing_then_sleeping("claude", MARKER);
    env.fake_tool("agy");

    // The secret travels in `agent_env`, as in a user's own environment (no `set_var`).
    let mut launch = launch_env(&env, &env.home());
    launch.agent_env.extend([
        (OsString::from("OXHERD_TEST_TOKEN"), OsString::from(SECRET)),
        (OsString::from("LANG"), OsString::from("C.UTF-8")),
    ]);
    let deps = LaunchDeps {
        terminal: Box::new(FixedTerminalProbe::INTERACTIVE),
        socket_name: guard.socket().to_string(),
        ..LaunchDeps::default()
    };
    let launched = serialized(|| run_launch(&launch, &deps)).unwrap();
    let services = launched.services;

    // One live agent that inherits the secret and prints the marker.
    let created = services
        .host
        .create(&CreateRequest {
            handle: Handle::of(SessionId(1)),
            program: tool,
            dir: env.home(),
            size: (80, 24),
            bar: oxherd::ui::session_bar::first_bar(
                Handle::of(SessionId(1)),
                "agent",
                KeyBindings::default().host_keys(),
            ),
            env_names: services.agent_env_names.clone(),
            keys: KeyBindings::default().host_keys(),
            theme: Theme::Dark,
            mouse: oxherd::session_host::HostMouse::Off,
        })
        .unwrap();
    assert!(created.pid > 1);
    // The marker is on the pane, so the agent output exists for the view to leak.
    wait_until("the agent prints its marker", || {
        guard
            .tmux(&["capture-pane", "-p", "-t", "=oxherd-1:"])
            .contains(MARKER)
    });

    let report = gather(
        &services.tools,
        services.host_probe.as_ref(),
        services.host.as_ref(),
        (services.terminal_facts)(MouseReporting::On, ThemeSignal::None),
        &services.location,
    );
    let text = report.lines().join("\n");

    assert!(text.contains("sessions: 1"), "{text}");
    assert!(!text.contains(SECRET), "{text}");
    assert!(!text.contains(MARKER), "{text}");
}
