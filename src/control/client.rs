//! The `oxherd ctl` client: hands one request to the manager and prints its answer.

use std::io::Write;
use std::process::ExitCode;

use super::args::CtlVerb;
use super::{
    Answer, CTL_POLL, CTL_TIMEOUT, ErrorMessage, MAX_ACTION_REQUEST_BYTES, Request, RequestId,
};
use crate::clock::Clock;
use crate::error::UserMessage;
use crate::process::PollTimer;
use crate::store::control::Mailbox;

/// Runs one `ctl` command (research CR-11, contracts/control-channel.md §4): prepares the
/// folders, writes the request, looks for its own answer every [`CTL_POLL`], and prints the
/// document of the answer as one line. The timer and the mailbox are injected, so a test drives
/// the wait without sleeping.
///
/// A document goes to `out` and exits 0; every failure is one three-part message on `err` and
/// exits 1 (contracts/cli.md §2, §4): an error answer, a request that is not handed over, an
/// answer that cannot be read, a closed standard output, and the end of the wait. At the end of
/// the wait the request is withdrawn and the answer is looked for once more, so an answer that
/// came at the deadline is used (C-11).
pub fn run(
    verb: &CtlVerb,
    mailbox: &mut dyn Mailbox,
    timer: &dyn PollTimer,
    clock: &dyn Clock,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let request = match verb {
        CtlVerb::List => Request::list(),
        CtlVerb::Output { session } => Request::output(session),
        CtlVerb::Send { session, prompt } => Request::send(session, prompt),
        CtlVerb::Spawn {
            project,
            name,
            tool,
            isolation,
            prompt,
        } => Request::spawn(
            project,
            name,
            tool.as_deref(),
            *isolation,
            prompt.as_deref(),
        ),
        CtlVerb::Stop { session } => Request::stop(session),
    };
    // The manager must not be handed a request it refuses as malformed for a reason the caller
    // can fix (C-19), so the size is checked before anything is written.
    let bytes = request.encode();
    if bytes.len() > MAX_ACTION_REQUEST_BYTES {
        return print_message(err, &ErrorMessage::prompt_too_large());
    }
    let id = RequestId::new(clock);
    if let Err(cause) = mailbox.prepare().and_then(|()| mailbox.submit(&id, &bytes)) {
        let next = format!(
            "check that {} is a folder you own, then run the command again",
            mailbox.control_dir().display()
        );
        return fail(
            err,
            "the request could not be handed to the manager",
            &next,
            Some(cause.to_string()),
        );
    }
    let started = timer.now();
    loop {
        match mailbox.take_answer(&id) {
            Ok(Some(bytes)) => return print_answer(&id, &bytes, out, err),
            Ok(None) => {}
            Err(_) => {
                let _ = mailbox.withdraw(&id);
                return unreadable(err);
            }
        }
        if timer.now().saturating_sub(started) >= CTL_TIMEOUT {
            return give_up(verb, &id, mailbox, out, err);
        }
        timer.sleep(CTL_POLL);
    }
}

/// The wait is over: withdraws the request, so the manager does not serve it later, then looks
/// once more, because the manager may have answered in between. No answer to a read means no
/// manager; no answer to an action means the action may still have been carried out (CA-15).
fn give_up(
    verb: &CtlVerb,
    id: &RequestId,
    mailbox: &mut dyn Mailbox,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    // A request that cannot be deleted still ends in the message; the manager drops it unserved
    // when it is older than the expiry of the control folder.
    let _ = mailbox.withdraw(id);
    match mailbox.take_answer(id) {
        Ok(Some(bytes)) => print_answer(id, &bytes, out, err),
        Ok(None) if verb.acts() => print_message(err, &ErrorMessage::manager_did_not_answer()),
        Ok(None) => fail(
            err,
            "the manager is not running",
            "start oxherd in a terminal, then run the command again",
            None,
        ),
        Err(_) => unreadable(err),
    }
}

/// Writes `message` to `err` and exits 1.
fn print_message(err: &mut dyn Write, message: &ErrorMessage) -> ExitCode {
    // A failed write to stderr leaves nothing else to report to.
    let _ = err
        .write_all(message.to_user_message().render().as_bytes())
        .and_then(|()| err.flush());
    ExitCode::FAILURE
}

/// Prints the answer `bytes` to `id`: its document as one compact line and `\n` on `out`, or its
/// error message on `err`.
fn print_answer(
    id: &RequestId,
    bytes: &[u8],
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode {
    let Ok(answer) = Answer::decode(bytes) else {
        return unreadable(err);
    };
    if answer.id != *id {
        return unreadable(err);
    }
    if let (false, Some(error)) = (answer.ok, &answer.error) {
        let text = error.to_user_message().render();
        let _ = err.write_all(text.as_bytes()).and_then(|()| err.flush());
        return ExitCode::FAILURE;
    }
    let Some(document) = answer.document else {
        return unreadable(err);
    };
    let Ok(mut line) = serde_json::to_string(&document) else {
        return unreadable(err);
    };
    line.push('\n');
    match out.write_all(line.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => fail(
            err,
            "the answer could not be written to standard output",
            "run the command again",
            None,
        ),
    }
}

/// The answer of the manager is there but is not an answer to this request.
fn unreadable(err: &mut dyn Write) -> ExitCode {
    fail(
        err,
        "the answer of the manager could not be read",
        "run the command again",
        None,
    )
}

/// Writes the three-part message of a failure of the command itself to `err` and exits 1.
fn fail(err: &mut dyn Write, failed: &str, next: &str, detail: Option<String>) -> ExitCode {
    let message = UserMessage {
        failed: failed.to_string(),
        unchanged: "nothing was changed".to_string(),
        next: next.to_string(),
        detail,
    };
    // A failed write to stderr leaves nothing else to report to.
    let _ = err
        .write_all(message.render().as_bytes())
        .and_then(|()| err.flush());
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::io;
    use std::path::PathBuf;
    use std::process::ExitCode;
    use std::rc::Rc;
    use std::time::{Duration, UNIX_EPOCH};

    use serde_json::{Value, json};

    use super::*;
    use crate::clock::FixedClock;
    use crate::control::args::CtlVerb;
    use crate::control::{
        Answer, CTL_POLL, ErrorMessage, MAX_ACTION_REQUEST_BYTES, Request, RequestId,
    };
    use crate::process::PollTimer;
    use crate::store::control::Mailbox;
    use crate::ui::testing::FakeTimer;

    /// A mailbox whose manager answers the request after `after` polls: every call is recorded.
    #[derive(Debug, Clone, Default)]
    struct FakeMailbox {
        inner: Rc<RefCell<Folder>>,
    }

    #[derive(Debug, Default)]
    struct Folder {
        events: Vec<String>,
        submitted: Vec<(RequestId, Vec<u8>)>,
        /// The ids `take_answer` was asked for, in order.
        asked: Vec<RequestId>,
        /// The answers in `responses/` by id; `take_answer` reads then deletes.
        answers: BTreeMap<String, Vec<u8>>,
        /// The answer to the request, given once `polls` has passed `after`.
        reply: Option<Value>,
        /// An error answer to the request, given like `reply`.
        failure: Option<ErrorMessage>,
        after: usize,
        polls: usize,
        /// Makes `prepare` fail with this message.
        prepare_error: Option<String>,
        /// Makes `submit` fail with this message.
        submit_error: Option<String>,
        /// Bytes returned as the answer at the first poll, whatever the document says.
        raw_answer: Option<Vec<u8>>,
    }

    impl FakeMailbox {
        /// The manager answers the first request with `document` at the poll number `after` + 1.
        fn replying(document: Value, after: usize) -> Self {
            let mailbox = Self::default();
            {
                let mut folder = mailbox.inner.borrow_mut();
                folder.reply = Some(document);
                folder.after = after;
            }
            mailbox
        }

        /// The manager answers the first request with the error `message` at the first poll.
        fn failing(message: ErrorMessage) -> Self {
            let mailbox = Self::default();
            mailbox.inner.borrow_mut().failure = Some(message);
            mailbox
        }

        /// The manager never answers.
        fn silent() -> Self {
            Self::default()
        }

        /// `prepare` fails with `message`.
        fn unpreparable(message: &str) -> Self {
            let mailbox = Self::default();
            mailbox.inner.borrow_mut().prepare_error = Some(message.to_string());
            mailbox
        }

        /// `submit` fails with `message`.
        fn unwritable(message: &str) -> Self {
            let mailbox = Self::default();
            mailbox.inner.borrow_mut().submit_error = Some(message.to_string());
            mailbox
        }

        /// The first poll finds `bytes` as the answer, as the manager's file would hold them.
        fn answering_with(bytes: Vec<u8>) -> Self {
            let mailbox = Self::default();
            mailbox.inner.borrow_mut().raw_answer = Some(bytes);
            mailbox
        }

        /// An answer to another caller's request, which is not this client's to read.
        fn add_answer_for(&self, id: &str, bytes: &[u8]) {
            self.inner
                .borrow_mut()
                .answers
                .insert(id.to_string(), bytes.to_vec());
        }

        fn events(&self) -> Vec<String> {
            self.inner.borrow().events.clone()
        }

        fn submitted(&self) -> Vec<(RequestId, Vec<u8>)> {
            self.inner.borrow().submitted.clone()
        }

        fn asked(&self) -> Vec<RequestId> {
            self.inner.borrow().asked.clone()
        }

        fn answer_ids(&self) -> Vec<String> {
            self.inner.borrow().answers.keys().cloned().collect()
        }
    }

    impl Mailbox for FakeMailbox {
        fn prepare(&mut self) -> io::Result<()> {
            let mut folder = self.inner.borrow_mut();
            folder.events.push("prepare".to_string());
            match &folder.prepare_error {
                Some(message) => Err(io::Error::other(message.clone())),
                None => Ok(()),
            }
        }

        fn submit(&mut self, id: &RequestId, bytes: &[u8]) -> io::Result<()> {
            let mut folder = self.inner.borrow_mut();
            folder.events.push("submit".to_string());
            if let Some(message) = &folder.submit_error {
                return Err(io::Error::other(message.clone()));
            }
            folder.submitted.push((id.clone(), bytes.to_vec()));
            Ok(())
        }

        fn take_answer(&mut self, id: &RequestId) -> io::Result<Option<Vec<u8>>> {
            let mut folder = self.inner.borrow_mut();
            folder.events.push("take".to_string());
            folder.asked.push(id.clone());
            folder.polls += 1;
            if let Some(bytes) = folder.raw_answer.take() {
                folder.answers.insert(id.as_str().to_string(), bytes);
            }
            if folder.polls > folder.after
                && let Some(document) = folder.reply.take()
            {
                let bytes = Answer::ok(id.clone(), document).encode();
                folder.answers.insert(id.as_str().to_string(), bytes);
            }
            if folder.polls > folder.after
                && let Some(message) = folder.failure.take()
            {
                let bytes = Answer::failed(id.clone(), message).encode();
                folder.answers.insert(id.as_str().to_string(), bytes);
            }
            Ok(folder.answers.remove(id.as_str()))
        }

        fn withdraw(&mut self, _id: &RequestId) -> io::Result<()> {
            self.inner.borrow_mut().events.push("withdraw".to_string());
            Ok(())
        }

        fn control_dir(&self) -> PathBuf {
            PathBuf::from("/h/.oxherd/control")
        }
    }

    struct Run {
        code: ExitCode,
        out: Vec<u8>,
        err: Vec<u8>,
        timer: FakeTimer,
    }

    fn run_list(mailbox: &mut FakeMailbox) -> Run {
        let timer = FakeTimer::default();
        let clock = FixedClock(UNIX_EPOCH + Duration::from_secs(1_797_239_287));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&CtlVerb::List, mailbox, &timer, &clock, &mut out, &mut err);
        Run {
            code,
            out,
            err,
            timer,
        }
    }

    fn succeeded(code: ExitCode) -> bool {
        format!("{code:?}") == format!("{:?}", ExitCode::SUCCESS)
    }

    fn document() -> Value {
        json!({"version": 1, "projects": [{"name": "web", "path": "/w", "missing": false,
                                            "sessions": []}], "unassigned": []})
    }

    #[test]
    fn the_client_prepares_then_submits_a_list_request() {
        let mut mailbox = FakeMailbox::replying(document(), 0);
        run_list(&mut mailbox);
        assert_eq!(mailbox.events()[..2], ["prepare", "submit"]);
        let submitted = mailbox.submitted();
        assert_eq!(submitted.len(), 1);
        assert_eq!(submitted[0].1, Request::list().encode());
    }

    /// The request the client writes for `verb`, as the manager would parse it.
    fn submitted_for(verb: &CtlVerb) -> (Vec<u8>, Request) {
        let mut mailbox = FakeMailbox::replying(json!({"version": 1}), 0);
        let timer = FakeTimer::default();
        let clock = FixedClock(UNIX_EPOCH + Duration::from_secs(1_797_239_287));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let _ = run(verb, &mut mailbox, &timer, &clock, &mut out, &mut err);
        let submitted = mailbox.submitted();
        assert_eq!(submitted.len(), 1, "{verb:?}");
        let bytes = submitted[0].1.clone();
        let request = Request::parse(&bytes).expect("a request the manager parses");
        (bytes, request)
    }

    #[test]
    fn each_acting_verb_is_encoded_into_its_request() {
        let send = CtlVerb::Send {
            session: "api/fix-login".to_string(),
            prompt: "yes, run the tests".to_string(),
        };
        let (bytes, request) = submitted_for(&send);
        assert_eq!(
            bytes,
            Request::send("api/fix-login", "yes, run the tests").encode()
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            json!({"version": 1, "verb": "send", "session": "api/fix-login",
                   "prompt": "yes, run the tests"})
        );
        assert_eq!(
            request,
            Request::send("api/fix-login", "yes, run the tests")
        );

        let stop = CtlVerb::Stop {
            session: "fix-login".to_string(),
        };
        let (bytes, request) = submitted_for(&stop);
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            json!({"version": 1, "verb": "stop", "session": "fix-login"})
        );
        assert_eq!(request, Request::stop("fix-login"));
    }

    #[test]
    fn spawn_writes_only_the_options_that_were_given() {
        let plain = CtlVerb::Spawn {
            project: "api".to_string(),
            name: "fix-login".to_string(),
            tool: None,
            isolation: true,
            prompt: None,
        };
        let (bytes, _) = submitted_for(&plain);
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            json!({"version": 1, "verb": "spawn", "project": "api", "name": "fix-login"})
        );

        let full = CtlVerb::Spawn {
            project: "/home/u/src/api".to_string(),
            name: "quick-look".to_string(),
            tool: Some("antigravity".to_string()),
            isolation: false,
            prompt: Some("read the README".to_string()),
        };
        let (bytes, request) = submitted_for(&full);
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            json!({"version": 1, "verb": "spawn", "project": "/home/u/src/api",
                   "name": "quick-look", "tool": "antigravity", "isolation": false,
                   "prompt": "read the README"})
        );
        assert_eq!(
            request,
            Request::spawn(
                "/home/u/src/api",
                "quick-look",
                Some("antigravity"),
                false,
                Some("read the README")
            )
        );
    }

    #[test]
    fn no_isolation_alone_writes_isolation_false_and_no_other_option() {
        let verb = CtlVerb::Spawn {
            project: "p".to_string(),
            name: "n".to_string(),
            tool: None,
            isolation: false,
            prompt: None,
        };
        let (bytes, _) = submitted_for(&verb);
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            json!({"version": 1, "verb": "spawn", "project": "p", "name": "n",
                   "isolation": false})
        );
    }

    #[test]
    fn non_ascii_text_is_written_as_raw_utf8() {
        let verb = CtlVerb::Send {
            session: "projeto/sessão".to_string(),
            prompt: "corrija o botão — 日本語 🚀\n\"citado\"".to_string(),
        };
        let (bytes, request) = submitted_for(&verb);
        let text = String::from_utf8(bytes).unwrap();
        for raw in ["sessão", "botão", "—", "日本語", "🚀"] {
            assert!(text.contains(raw), "{raw} in {text}");
        }
        assert!(!text.contains("\\u"), "{text}");
        assert_eq!(
            request,
            Request::send("projeto/sessão", "corrija o botão — 日本語 🚀\n\"citado\"")
        );
    }

    #[test]
    fn an_acting_verb_prints_the_document_it_is_answered_with() {
        let answer = json!({"version": 1, "session": "api/fix", "delivery": "sent"});
        let mut mailbox = FakeMailbox::replying(answer.clone(), 0);
        let timer = FakeTimer::default();
        let clock = FixedClock(UNIX_EPOCH + Duration::from_secs(1_797_239_287));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let verb = CtlVerb::Send {
            session: "api/fix".to_string(),
            prompt: "go".to_string(),
        };
        let code = run(&verb, &mut mailbox, &timer, &clock, &mut out, &mut err);
        assert!(succeeded(code));
        assert_eq!(
            String::from_utf8(out).unwrap(),
            format!("{}\n", serde_json::to_string(&answer).unwrap())
        );
        assert!(err.is_empty());
    }

    #[test]
    fn the_document_is_printed_as_one_compact_line_and_the_exit_is_zero() {
        let mut mailbox = FakeMailbox::replying(document(), 0);
        let run = run_list(&mut mailbox);
        assert!(succeeded(run.code));
        let mut expected = serde_json::to_string(&document()).unwrap();
        expected.push('\n');
        assert_eq!(run.out_lines(), 1);
        assert_eq!(String::from_utf8(run.out.clone()).unwrap(), expected);
        assert!(run.err.is_empty());
    }

    #[test]
    fn the_client_polls_every_ctl_poll_until_the_answer_is_there() {
        let mut mailbox = FakeMailbox::replying(document(), 3);
        let run = run_list(&mut mailbox);
        assert!(succeeded(run.code));
        assert_eq!(run.timer.now(), 3 * CTL_POLL);
        assert_eq!(mailbox.asked().len(), 4);
    }

    #[test]
    fn the_client_asks_only_for_its_own_answer_and_leaves_the_others() {
        let mut mailbox = FakeMailbox::replying(document(), 1);
        mailbox.add_answer_for("other-1", br#"{"id":"other-1"}"#);
        run_list(&mut mailbox);
        let own = mailbox.submitted()[0].0.clone();
        assert!(mailbox.asked().iter().all(|asked| *asked == own));
        assert_eq!(mailbox.answer_ids(), ["other-1"]);
    }

    #[test]
    fn the_answer_is_taken_which_reads_and_deletes_it() {
        let mut mailbox = FakeMailbox::replying(document(), 0);
        run_list(&mut mailbox);
        // The fake deletes an answer only in `take_answer`, as the real mailbox does (FR-024).
        assert!(mailbox.answer_ids().is_empty());
        assert!(!mailbox.events().contains(&"withdraw".to_string()));
    }

    fn unknown_session() -> ErrorMessage {
        ErrorMessage {
            failed: "no session matches \"fix-logn\"".to_string(),
            unchanged: "nothing was changed".to_string(),
            next: "run oxherd ctl list to see the session names".to_string(),
            detail: None,
        }
    }

    fn run_output(mailbox: &mut FakeMailbox) -> Run {
        let timer = FakeTimer::default();
        let clock = FixedClock(UNIX_EPOCH + Duration::from_secs(1_797_239_287));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let verb = CtlVerb::Output {
            session: "fix-logn".to_string(),
        };
        let code = run(&verb, mailbox, &timer, &clock, &mut out, &mut err);
        Run {
            code,
            out,
            err,
            timer,
        }
    }

    #[test]
    fn an_error_answer_is_rendered_to_stderr_and_stdout_stays_empty() {
        let mut mailbox = FakeMailbox::failing(unknown_session());
        let run = run_output(&mut mailbox);
        assert!(!succeeded(run.code));
        assert!(run.out.is_empty());
        assert_eq!(
            String::from_utf8(run.err).unwrap(),
            "error: no session matches \"fix-logn\"\n\
             unchanged: nothing was changed\n\
             next: run oxherd ctl list to see the session names\n"
        );
    }

    #[test]
    fn an_error_answer_with_detail_ends_with_its_detail_lines() {
        let mut message = unknown_session();
        message.detail = Some("web/docs (/a/web)\napi/docs (/a/api)".to_string());
        let mut mailbox = FakeMailbox::failing(message);
        let run = run_output(&mut mailbox);
        assert!(!succeeded(run.code));
        assert!(run.out.is_empty());
        assert_eq!(
            String::from_utf8(run.err).unwrap(),
            "error: no session matches \"fix-logn\"\n\
             unchanged: nothing was changed\n\
             next: run oxherd ctl list to see the session names\n\
             detail:\n\
             web/docs (/a/web)\n\
             api/docs (/a/api)\n"
        );
    }

    #[test]
    fn an_error_answer_is_taken_so_it_is_deleted() {
        let mut mailbox = FakeMailbox::failing(unknown_session());
        run_output(&mut mailbox);
        assert!(mailbox.answer_ids().is_empty());
        assert!(!mailbox.events().contains(&"withdraw".to_string()));
    }

    const NOT_RUNNING: &str = "error: the manager is not running\n\
                               unchanged: nothing was changed\n\
                               next: start oxherd in a terminal, then run the command again\n";

    const UNREADABLE: &str = "error: the answer of the manager could not be read\n\
                              unchanged: nothing was changed\n\
                              next: run the command again\n";

    #[test]
    fn no_answer_prints_the_manager_is_not_running_at_ctl_timeout_and_exits_1() {
        let mut mailbox = FakeMailbox::silent();
        let run = run_list(&mut mailbox);
        assert!(!succeeded(run.code));
        assert_eq!(run.timer.now(), CTL_TIMEOUT);
        assert!(run.out.is_empty());
        assert_eq!(String::from_utf8(run.err).unwrap(), NOT_RUNNING);
    }

    #[test]
    fn no_answer_withdraws_the_request_before_the_last_look() {
        let mut mailbox = FakeMailbox::silent();
        run_list(&mut mailbox);
        let events = mailbox.events();
        let withdrawn = events.iter().position(|event| event == "withdraw").unwrap();
        assert_eq!(
            events.iter().filter(|event| *event == "withdraw").count(),
            1
        );
        assert_eq!(events[withdrawn + 1], "take");
        assert_eq!(events.len(), withdrawn + 2);
    }

    #[test]
    fn an_answer_that_appears_at_the_deadline_is_used() {
        // The loop polls at 0, 100, ... 10 000 ms; the answer shows up one poll later, which is
        // the look the deadline path makes after it withdrew the request.
        let polls_in_the_loop = (CTL_TIMEOUT.as_millis() / CTL_POLL.as_millis()) as usize + 1;
        let mut mailbox = FakeMailbox::replying(document(), polls_in_the_loop);
        let run = run_list(&mut mailbox);
        assert!(succeeded(run.code));
        assert_eq!(run.out_lines(), 1);
        assert!(run.err.is_empty());
        assert!(mailbox.events().contains(&"withdraw".to_string()));
    }

    const NOT_ANSWERED: &str = "error: the manager did not answer\n\
                                unchanged: the action may still have been carried out\n\
                                next: run oxherd ctl list to check, then run the command again if needed\n";

    const TOO_LARGE: &str = "error: the prompt is too large to send\n\
                             unchanged: nothing was sent\n\
                             next: shorten the prompt to at most 50000 characters\n";

    fn run_verb(verb: &CtlVerb, mailbox: &mut FakeMailbox) -> Run {
        let timer = FakeTimer::default();
        let clock = FixedClock(UNIX_EPOCH + Duration::from_secs(1_797_239_287));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(verb, mailbox, &timer, &clock, &mut out, &mut err);
        Run {
            code,
            out,
            err,
            timer,
        }
    }

    fn acting_verbs() -> Vec<CtlVerb> {
        vec![
            CtlVerb::Send {
                session: "api/fix-login".to_string(),
                prompt: "yes".to_string(),
            },
            CtlVerb::Spawn {
                project: "api".to_string(),
                name: "fix-login".to_string(),
                tool: None,
                isolation: true,
                prompt: None,
            },
            CtlVerb::Stop {
                session: "api/fix-login".to_string(),
            },
        ]
    }

    /// CA-15, FR-009, US6-6: an action that gets no answer may still have been carried out.
    #[test]
    fn no_answer_to_an_action_says_it_may_still_have_been_carried_out() {
        for verb in acting_verbs() {
            let mut mailbox = FakeMailbox::silent();
            let run = run_verb(&verb, &mut mailbox);
            assert!(!succeeded(run.code), "{verb:?}");
            assert_eq!(run.timer.now(), CTL_TIMEOUT, "{verb:?}");
            assert!(run.out.is_empty(), "{verb:?}");
            assert_eq!(
                String::from_utf8(run.err).unwrap(),
                NOT_ANSWERED,
                "{verb:?}"
            );
            let events = mailbox.events();
            assert_eq!(
                events.iter().filter(|event| *event == "withdraw").count(),
                1,
                "{verb:?}"
            );
            assert_eq!(events.last().map(String::as_str), Some("take"), "{verb:?}");
        }
    }

    #[test]
    fn an_answer_to_an_action_that_appears_at_the_deadline_is_used() {
        let polls_in_the_loop = (CTL_TIMEOUT.as_millis() / CTL_POLL.as_millis()) as usize + 1;
        for verb in acting_verbs() {
            let mut mailbox = FakeMailbox::replying(
                json!({"version": 1, "outcome": "stopping"}),
                polls_in_the_loop,
            );
            let run = run_verb(&verb, &mut mailbox);
            assert!(succeeded(run.code), "{verb:?}");
            assert_eq!(run.out_lines(), 1, "{verb:?}");
            assert!(run.err.is_empty(), "{verb:?}");
        }
    }

    #[test]
    fn a_read_keeps_the_manager_is_not_running_message() {
        let verb = CtlVerb::Output {
            session: "api/fix-login".to_string(),
        };
        let mut mailbox = FakeMailbox::silent();
        let run = run_verb(&verb, &mut mailbox);
        assert!(!succeeded(run.code));
        assert_eq!(String::from_utf8(run.err).unwrap(), NOT_RUNNING);
    }

    /// C-19, CA-04: a request over 262,144 bytes is not written.
    #[test]
    fn an_encoded_request_over_the_bound_prints_too_large_and_submits_nothing() {
        let too_big = |verb: CtlVerb| {
            let mut mailbox = FakeMailbox::silent();
            let run = run_verb(&verb, &mut mailbox);
            assert!(!succeeded(run.code), "{verb:?}");
            assert!(run.out.is_empty(), "{verb:?}");
            assert_eq!(String::from_utf8(run.err).unwrap(), TOO_LARGE);
            assert!(mailbox.submitted().is_empty());
            assert!(mailbox.events().is_empty(), "{:?}", mailbox.events());
            assert_eq!(run.timer.now(), Duration::ZERO);
        };
        too_big(CtlVerb::Send {
            session: "api/x".to_string(),
            prompt: "a".repeat(MAX_ACTION_REQUEST_BYTES),
        });
        too_big(CtlVerb::Spawn {
            project: "api".to_string(),
            name: "x".to_string(),
            tool: None,
            isolation: true,
            prompt: Some("a".repeat(MAX_ACTION_REQUEST_BYTES)),
        });
    }

    #[test]
    fn a_request_of_exactly_the_bound_is_written() {
        let overhead = Request::send("api/x", "").encode().len();
        let prompt = "a".repeat(MAX_ACTION_REQUEST_BYTES - overhead);
        let verb = CtlVerb::Send {
            session: "api/x".to_string(),
            prompt,
        };
        let mut mailbox = FakeMailbox::replying(json!({"version": 1}), 0);
        run_verb(&verb, &mut mailbox);
        let submitted = mailbox.submitted();
        assert_eq!(submitted.len(), 1);
        assert_eq!(submitted[0].1.len(), MAX_ACTION_REQUEST_BYTES);
    }

    /// A prompt that obeys the prompt rules (at most 50,000 characters, no control characters
    /// other than line break and tab) always fits, in the worst cases for the encoding.
    #[test]
    fn a_prompt_that_obeys_the_prompt_rules_always_fits() {
        let worst = ["\u{1F600}", "\"", "\\", "\n", "\t"];
        for unit in worst {
            let prompt = unit.repeat(50_000);
            assert_eq!(prompt.chars().count(), 50_000);
            let verb = CtlVerb::Send {
                session: "a".repeat(512),
                prompt,
            };
            let mut mailbox = FakeMailbox::replying(json!({"version": 1}), 0);
            let run = run_verb(&verb, &mut mailbox);
            assert!(succeeded(run.code), "{unit:?}");
            let submitted = mailbox.submitted();
            assert_eq!(submitted.len(), 1, "{unit:?}");
            assert!(
                submitted[0].1.len() <= MAX_ACTION_REQUEST_BYTES,
                "{unit:?}: {}",
                submitted[0].1.len()
            );
        }
    }

    #[test]
    fn an_answer_with_another_id_is_not_the_answer() {
        let other = Answer::ok(RequestId::new(&FixedClock(UNIX_EPOCH)), document()).encode();
        let mut mailbox = FakeMailbox::answering_with(other);
        let run = run_list(&mut mailbox);
        assert!(!succeeded(run.code));
        assert!(run.out.is_empty());
        assert_eq!(String::from_utf8(run.err).unwrap(), UNREADABLE);
    }

    #[test]
    fn an_answer_that_does_not_parse_is_not_the_answer() {
        let mut mailbox = FakeMailbox::answering_with(b"{not json".to_vec());
        let run = run_list(&mut mailbox);
        assert!(!succeeded(run.code));
        assert!(run.out.is_empty());
        assert_eq!(String::from_utf8(run.err).unwrap(), UNREADABLE);
    }

    /// A standard output that was closed: every write fails.
    struct ClosedOut;

    impl io::Write for ClosedOut {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }

    #[test]
    fn a_closed_stdout_prints_the_stdout_message_and_exits_1() {
        let mut mailbox = FakeMailbox::replying(document(), 0);
        let timer = FakeTimer::default();
        let clock = FixedClock(UNIX_EPOCH + Duration::from_secs(1_797_239_287));
        let mut err = Vec::new();
        let code = run(
            &CtlVerb::List,
            &mut mailbox,
            &timer,
            &clock,
            &mut ClosedOut,
            &mut err,
        );
        assert!(!succeeded(code));
        assert_eq!(
            String::from_utf8(err).unwrap(),
            "error: the answer could not be written to standard output\n\
             unchanged: nothing was changed\n\
             next: run the command again\n"
        );
    }

    const NOT_HANDED_OVER: &str = "error: the request could not be handed to the manager\n\
         unchanged: nothing was changed\n\
         next: check that /h/.oxherd/control is a folder you own, then run the command again\n\
         detail:\n";

    #[test]
    fn a_mailbox_that_cannot_prepare_prints_the_hand_over_message_and_exits_1() {
        let mut mailbox = FakeMailbox::unpreparable("exists and is not a directory");
        let run = run_list(&mut mailbox);
        assert!(!succeeded(run.code));
        assert!(run.out.is_empty());
        assert_eq!(
            String::from_utf8(run.err).unwrap(),
            format!("{NOT_HANDED_OVER}exists and is not a directory\n")
        );
        assert_eq!(mailbox.events(), ["prepare"]);
    }

    #[test]
    fn a_mailbox_that_cannot_write_the_request_prints_the_hand_over_message_and_exits_1() {
        let mut mailbox = FakeMailbox::unwritable("permission denied");
        let run = run_list(&mut mailbox);
        assert!(!succeeded(run.code));
        assert!(run.out.is_empty());
        assert_eq!(
            String::from_utf8(run.err).unwrap(),
            format!("{NOT_HANDED_OVER}permission denied\n")
        );
        assert_eq!(mailbox.events(), ["prepare", "submit"]);
    }

    impl Run {
        fn out_lines(&self) -> usize {
            self.out.iter().filter(|byte| **byte == b'\n').count()
        }
    }
}
