//! Sending a prompt into a session's pane: the only place that writes input to tmux
//! (contracts/session-host.md §1 and §2, research Q-01 to Q-03).

use std::ffi::{OsStr, OsString};

use super::{Handle, HostFailure, TmuxGateway, config, failure_from};
use crate::sessions::prompt::PromptText;

/// What failed when a prompt could not be sent.
pub(super) const SEND_WHAT: &str = "send the prompt";

/// The tmux buffer that carries one prompt: `<handle>-prompt`.
fn buffer_name(handle: &Handle) -> String {
    format!("{}-prompt", handle.as_str())
}

fn words(words: &[&str]) -> Vec<OsString> {
    words.iter().map(OsString::from).collect()
}

/// Call 1: the buffer is loaded from stdin, so the text is never in argv.
fn load_args(buffer: &str) -> Vec<OsString> {
    words(&["load-buffer", "-b", buffer, "-"])
}

/// Call 2: a bracketed paste of the buffer (`-p`, with line breaks kept as they are by `-r`, and
/// the buffer deleted by `-d`), then one `Enter`.
fn paste_args(handle: &Handle, buffer: &str) -> Vec<OsString> {
    let target = format!("={}:", handle.as_str());
    words(&[
        "paste-buffer",
        "-p",
        "-r",
        "-d",
        "-b",
        buffer,
        "-t",
        &target,
        config::SEPARATOR,
        "send-keys",
        "-t",
        &target,
        "Enter",
    ])
}

/// Call 2′: the cleanup of a buffer that call 2 did not delete.
fn delete_args(buffer: &str) -> Vec<OsString> {
    words(&["delete-buffer", "-b", buffer])
}

impl TmuxGateway {
    /// Delivers `text` to the pane of `handle`: load the buffer from stdin, paste it, and press
    /// `Enter`. A failed load sends nothing; a failed paste deletes the buffer, best effort, and
    /// sends no `Enter`.
    pub(super) fn send_prompt(
        &self,
        handle: &Handle,
        text: &PromptText,
    ) -> Result<(), HostFailure> {
        let buffer = buffer_name(handle);

        let load = self.argv(&load_args(&buffer));
        let load: Vec<&OsStr> = load.iter().map(OsString::as_os_str).collect();
        let loaded = self.runner.run_with_input(
            &self.program,
            &load,
            &self.child_env(),
            text.as_bytes(),
            self.timeout,
        );
        match loaded {
            Ok(output) if output.status.success() => {}
            other => return Err(failure_from(SEND_WHAT, other, self.timeout)),
        }

        match self.run(&self.argv(&paste_args(handle, &buffer))) {
            Ok(output) if output.status.success() => Ok(()),
            other => {
                // The buffer is still there when the paste did not run; its result does not
                // matter, the paste's failure is what is reported.
                let _ = self.run(&self.argv(&delete_args(&buffer)));
                Err(failure_from(SEND_WHAT, other, self.timeout))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::{ScriptedForeground, ScriptedRunner};
    use crate::sessions::SessionId;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::time::Duration;

    const SOCKET: &str = "oxherd-t-1";
    const TIMEOUT: Duration = Duration::from_secs(2);

    fn handle(id: u64) -> Handle {
        Handle::of(SessionId(id))
    }

    fn os(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    fn gateway(runner: &Rc<ScriptedRunner>) -> TmuxGateway {
        TmuxGateway::new(
            Box::new(Rc::clone(runner)),
            Box::new(ScriptedForeground::exits(0)),
            PathBuf::from("/usr/bin/tmux"),
            SOCKET.to_string(),
            vec![(OsString::from("PATH"), OsString::from("/bin"))],
            TIMEOUT,
        )
    }

    fn prompt(text: &str) -> PromptText {
        PromptText::parse(text).unwrap()
    }

    fn argvs(runner: &ScriptedRunner) -> Vec<Vec<OsString>> {
        runner.calls().into_iter().map(|(_, args)| args).collect()
    }

    #[test]
    fn send_text_argv_and_stdin() {
        let runner = Rc::new(ScriptedRunner::exits(0, "", ""));
        let text = "first line\nsecond ; line\n\tthird \u{e9}";

        gateway(&runner)
            .send_prompt(&handle(3), &prompt(text))
            .unwrap();

        assert_eq!(
            argvs(&runner),
            [
                os(&["-L", SOCKET, "load-buffer", "-b", "oxherd-3-prompt", "-"]),
                os(&[
                    "-L",
                    SOCKET,
                    "paste-buffer",
                    "-p",
                    "-r",
                    "-d",
                    "-b",
                    "oxherd-3-prompt",
                    "-t",
                    "=oxherd-3:",
                    ";",
                    "send-keys",
                    "-t",
                    "=oxherd-3:",
                    "Enter",
                ]),
            ]
        );
        // Only the first call carries input, and it is the text, byte for byte.
        assert_eq!(runner.inputs(), [text.as_bytes().to_vec(), Vec::new()]);
    }

    #[test]
    fn argv_never_contains_text() {
        let runner = Rc::new(ScriptedRunner::sequence(&[
            (0, "", ""),
            (1, "", "no such pane"),
            (0, "", ""),
        ]));
        let sentinel = "sentinel-prompt-text";

        let result = gateway(&runner).send_prompt(&handle(3), &prompt(sentinel));
        let failure = result.unwrap_err();

        let argv: Vec<String> = argvs(&runner)
            .iter()
            .flatten()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(argv.iter().all(|arg| !arg.contains("sentinel")), "{argv:?}");
        assert!(!failure.detail.contains("sentinel"));
        assert!(!failure.what.contains("sentinel"));
    }

    #[test]
    fn load_failure_skips_paste() {
        let runner = Rc::new(ScriptedRunner::exits(1, "", "no server running on /tmp/x"));

        let failure = gateway(&runner)
            .send_prompt(&handle(3), &prompt("hello"))
            .unwrap_err();

        assert_eq!(failure.what, "send the prompt");
        assert_eq!(failure.detail, "no server running on /tmp/x");
        // One call only: no paste, no Enter, and no delete (nothing was loaded).
        assert_eq!(argvs(&runner).len(), 1);
    }

    #[test]
    fn paste_failure_deletes_buffer() {
        let runner = Rc::new(ScriptedRunner::sequence(&[
            (0, "", ""),
            (1, "", "can't find pane: oxherd-3"),
            (0, "", ""),
        ]));

        let failure = gateway(&runner)
            .send_prompt(&handle(3), &prompt("hello"))
            .unwrap_err();

        assert_eq!(failure.what, "send the prompt");
        assert_eq!(failure.detail, "can't find pane: oxherd-3");
        let calls = argvs(&runner);
        assert_eq!(calls.len(), 3);
        assert_eq!(
            calls[2],
            os(&["-L", SOCKET, "delete-buffer", "-b", "oxherd-3-prompt"])
        );
    }
}
