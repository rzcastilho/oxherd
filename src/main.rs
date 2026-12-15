use std::io::Write;
use std::process::ExitCode;

use oxherd::error::terminal_failure;
use oxherd::launch::{LaunchDeps, LaunchEnv, run_launch};
use oxherd::ui::run_main_screen;

fn main() -> ExitCode {
    // Arguments are ignored (R-22).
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
