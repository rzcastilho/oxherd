use std::ffi::OsString;
use std::io::Write;
use std::process::ExitCode;

use oxherd::clock::SystemClock;
use oxherd::control::args::{CtlVerb, Invocation, USAGE, VERSION_LINE, parse};
use oxherd::control::client;
use oxherd::error::{UserMessage, terminal_failure};
use oxherd::launch::{LaunchDeps, LaunchEnv, run_launch};
use oxherd::platform::oxherd_home;
use oxherd::process::StdPollTimer;
use oxherd::store::StateLocation;
use oxherd::store::control::ClientMailbox;
use oxherd::ui::run_main_screen;

fn main() -> ExitCode {
    // The arguments are read once, here, and before anything touches the disk (research CR-01).
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match parse(&args) {
        Invocation::Manager => run_manager(),
        Invocation::Version => version(),
        Invocation::Ctl(verb) => run_ctl(&verb),
        Invocation::Usage => usage(),
    }
}

/// Prints the version line, without any disk or environment access (025 contracts/cli-version.md).
fn version() -> ExitCode {
    match std::io::stdout().write_all(VERSION_LINE.as_bytes()) {
        Ok(()) => ExitCode::SUCCESS,
        // A failed write (a closed pipe) leaves nothing else to print.
        Err(_) => ExitCode::FAILURE,
    }
}

/// Prints the usage text and fails, without any disk access.
fn usage() -> ExitCode {
    // A failed write to stderr leaves nothing else to report to.
    let _ = std::io::stderr().write_all(USAGE.as_bytes());
    ExitCode::FAILURE
}

/// The `ctl` command: asks the running manager through the control folder. It needs `HOME` and
/// nothing else: no instance guard, no saved state, no terminal (FR-023, research CR-02).
fn run_ctl(verb: &CtlVerb) -> ExitCode {
    let env = LaunchEnv {
        home: std::env::var_os("HOME"),
        ..LaunchEnv::default()
    };
    let root = match oxherd_home(&env) {
        Ok(root) => root,
        Err(detail) => {
            let message = UserMessage {
                failed: "the oxherd folder could not be determined".to_string(),
                unchanged: "nothing was changed".to_string(),
                next: "set HOME to your home directory, then run the command again".to_string(),
                detail: Some(detail),
            };
            // A failed write to stderr leaves nothing else to report to.
            let _ = std::io::stderr().write_all(message.render().as_bytes());
            return ExitCode::FAILURE;
        }
    };
    let mut mailbox = ClientMailbox::new(&StateLocation::new(root));
    client::run(
        verb,
        &mut mailbox,
        &StdPollTimer::default(),
        &SystemClock,
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    )
}

fn run_manager() -> ExitCode {
    let env = LaunchEnv::from_process();
    let outcome = run_launch(&env, &LaunchDeps::default()).map_err(|error| error.user_message());
    let result = outcome.and_then(|mut launched| {
        // Step 7. The terminal is restored before an error comes back.
        run_main_screen(&mut launched.app, &mut launched.services).map_err(terminal_failure)
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            // A failed write to stderr leaves nothing else to report to.
            let _ = std::io::stderr().write_all(message.render().as_bytes());
            ExitCode::FAILURE
        }
    }
}
