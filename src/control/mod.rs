//! The control interface: `oxherd ctl list` and `oxherd ctl output` over the control folder.

pub mod args;
pub mod client;
pub mod documents;
pub mod prompt;
pub mod resolve;

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read};
use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::clock::Clock;
use crate::error::UserMessage;
use crate::session_host::MAIN_HANDLE;
use crate::sessions::name::SessionNameError;
use prompt::PromptRefusal;
use resolve::Candidate;

/// Requests the manager answers in one control check (data-model.md §11).
pub const CONTROL_BATCH: usize = 16;
/// The most bytes of a `list`, `output`, or `stop` request, or of an unknown verb, that are
/// accepted (data-model.md §11).
pub const MAX_REQUEST_BYTES: usize = 65_536;
/// The most bytes of any request that are accepted; only `send` and `spawn` may be bigger than
/// [`MAX_REQUEST_BYTES`] (data-model.md §2, research CA-03).
pub const MAX_ACTION_REQUEST_BYTES: usize = 262_144;
/// How old a request or an answer file gets before the manager deletes it (data-model.md §11).
pub const CONTROL_EXPIRY: Duration = Duration::from_secs(60);
/// How long the client waits for an answer (data-model.md §11).
pub const CTL_TIMEOUT: Duration = Duration::from_secs(10);
/// How often the client looks for its answer (data-model.md §11).
pub const CTL_POLL: Duration = Duration::from_millis(100);

/// The `version` of the request and answer documents.
const VERSION: u64 = 1;
/// The longest verb text that an unknown-verb message repeats.
const VERB_TEXT_LIMIT: usize = 64;

/// `RequestId`: the file name of a request and of its answer (data-model.md §2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RequestId(String);

impl RequestId {
    /// `<pid>-<unix-nanos>-<4 hex>`: unique across processes by the pid, and within one by the
    /// time and the random part (research CR-05). A time before the epoch counts as the epoch.
    pub fn new(clock: &dyn Clock) -> Self {
        let nanos = clock
            .now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let random = RandomState::new().build_hasher().finish() & 0xffff;
        Self(format!("{}-{nanos}-{random:04x}", std::process::id()))
    }

    /// `text` as an id when it matches `^[A-Za-z0-9-]{1,64}$`, which no path can escape from.
    pub fn parse(text: &str) -> Option<Self> {
        let valid = (1..=64).contains(&text.len())
            && text
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
        valid.then(|| Self(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for RequestId {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        Self::parse(&text).ok_or_else(|| format!("not a request id: {text:?}"))
    }
}

impl From<RequestId> for String {
    fn from(id: RequestId) -> Self {
        id.0
    }
}

/// The verbs a manager knows, with the fields of each (data-model.md §2).
#[derive(Clone, PartialEq, Eq)]
pub enum RequestVerb {
    List,
    Output {
        session: String,
    },
    Send {
        session: String,
        prompt: String,
    },
    Spawn {
        project: String,
        name: String,
        tool: Option<String>,
        /// `true` when the field is absent.
        isolation: bool,
        prompt: Option<String>,
    },
    Stop {
        session: String,
    },
}

/// Written by hand so the prompt text of `send` and `spawn` never reaches a `Debug` output
/// (plan.md Constraints).
impl std::fmt::Debug for RequestVerb {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::List => formatter.write_str("List"),
            Self::Output { session } => formatter
                .debug_struct("Output")
                .field("session", session)
                .finish(),
            Self::Send { session, prompt } => formatter
                .debug_struct("Send")
                .field("session", session)
                .field("prompt", &format_args!("<{} bytes>", prompt.len()))
                .finish(),
            Self::Spawn {
                project,
                name,
                tool,
                isolation,
                prompt,
            } => formatter
                .debug_struct("Spawn")
                .field("project", project)
                .field("name", name)
                .field("tool", tool)
                .field("isolation", isolation)
                .field("prompt", &prompt.as_ref().map(|text| text.len()))
                .finish(),
            Self::Stop { session } => formatter
                .debug_struct("Stop")
                .field("session", session)
                .finish(),
        }
    }
}

/// `Request`: what the client writes to `requests/<id>.json` (data-model.md §2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Always 1: another value in a file is read as 1.
    pub version: u64,
    pub verb: RequestVerb,
}

/// Why a request file is not served as asked (contracts/documents.md §1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestError {
    /// Too big, not UTF-8, not a JSON object, or a required field is missing or of another type.
    Malformed,
    /// A well-formed request with another verb. `verb` has no control characters and is cut to
    /// 64 characters, so it can go into a message (research CR-07).
    UnknownVerb { verb: String },
}

impl Request {
    fn of(verb: RequestVerb) -> Self {
        Self {
            version: VERSION,
            verb,
        }
    }

    pub fn list() -> Self {
        Self::of(RequestVerb::List)
    }

    pub fn output(session: &str) -> Self {
        Self::of(RequestVerb::Output {
            session: session.to_string(),
        })
    }

    pub fn send(session: &str, prompt: &str) -> Self {
        Self::of(RequestVerb::Send {
            session: session.to_string(),
            prompt: prompt.to_string(),
        })
    }

    pub fn spawn(
        project: &str,
        name: &str,
        tool: Option<&str>,
        isolation: bool,
        prompt: Option<&str>,
    ) -> Self {
        Self::of(RequestVerb::Spawn {
            project: project.to_string(),
            name: name.to_string(),
            tool: tool.map(str::to_string),
            isolation,
            prompt: prompt.map(str::to_string),
        })
    }

    pub fn stop(session: &str) -> Self {
        Self::of(RequestVerb::Stop {
            session: session.to_string(),
        })
    }

    /// The bytes the client writes. Only the fields the verb has are written, and an absent
    /// option of `spawn` writes no field; non-ASCII text is raw UTF-8 (contracts/documents.md §1).
    pub fn encode(&self) -> Vec<u8> {
        let mut body = serde_json::Map::new();
        body.insert("version".to_string(), Value::from(self.version));
        let mut put = |key: &str, value: Value| {
            body.insert(key.to_string(), value);
        };
        match &self.verb {
            RequestVerb::List => put("verb", "list".into()),
            RequestVerb::Output { session } => {
                put("verb", "output".into());
                put("session", session.as_str().into());
            }
            RequestVerb::Send { session, prompt } => {
                put("verb", "send".into());
                put("session", session.as_str().into());
                put("prompt", prompt.as_str().into());
            }
            RequestVerb::Spawn {
                project,
                name,
                tool,
                isolation,
                prompt,
            } => {
                put("verb", "spawn".into());
                put("project", project.as_str().into());
                put("name", name.as_str().into());
                if let Some(tool) = tool {
                    put("tool", tool.as_str().into());
                }
                if !isolation {
                    put("isolation", false.into());
                }
                if let Some(prompt) = prompt {
                    put("prompt", prompt.as_str().into());
                }
            }
            RequestVerb::Stop { session } => {
                put("verb", "stop".into());
                put("session", session.as_str().into());
            }
        }
        Value::Object(body).to_string().into_bytes()
    }

    /// Validate `bytes` in the order of data-model.md §2; the first failure wins. `bytes` come
    /// from [`read_capped`], so one more than the largest cap means "too big".
    pub fn parse(bytes: &[u8]) -> Result<Self, RequestError> {
        if bytes.len() > MAX_ACTION_REQUEST_BYTES {
            return Err(RequestError::Malformed);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| RequestError::Malformed)?;
        let Ok(Value::Object(object)) = serde_json::from_str::<Value>(text) else {
            return Err(RequestError::Malformed);
        };
        let Some(Value::String(verb)) = object.get("verb") else {
            return Err(RequestError::Malformed);
        };
        let verb = verb.as_str();
        if !matches!(verb, "send" | "spawn") && bytes.len() > MAX_REQUEST_BYTES {
            return Err(RequestError::Malformed);
        }
        let required = |key: &str| match object.get(key) {
            Some(Value::String(value)) => Ok(value.clone()),
            _ => Err(RequestError::Malformed),
        };
        // An absent field is `None`; a field of another type, `null` included, is malformed.
        let optional = |key: &str| match object.get(key) {
            None => Ok(None),
            Some(Value::String(value)) => Ok(Some(value.clone())),
            Some(_) => Err(RequestError::Malformed),
        };
        let verb = match verb {
            "list" => RequestVerb::List,
            "output" => RequestVerb::Output {
                session: required("session")?,
            },
            "send" => RequestVerb::Send {
                session: required("session")?,
                prompt: required("prompt")?,
            },
            "spawn" => RequestVerb::Spawn {
                project: required("project")?,
                name: required("name")?,
                tool: optional("tool")?,
                isolation: match object.get("isolation") {
                    None => true,
                    Some(Value::Bool(isolation)) => *isolation,
                    Some(_) => return Err(RequestError::Malformed),
                },
                prompt: optional("prompt")?,
            },
            "stop" => RequestVerb::Stop {
                session: required("session")?,
            },
            other => {
                return Err(RequestError::UnknownVerb {
                    verb: other
                        .chars()
                        .filter(|character| !character.is_control())
                        .take(VERB_TEXT_LIMIT)
                        .collect(),
                });
            }
        };
        Ok(Self::of(verb))
    }
}

/// Read at most [`MAX_ACTION_REQUEST_BYTES`] + 1 bytes, so memory stays bounded whatever the
/// file size (research CR-07, CA-03).
pub fn read_capped(reader: &mut dyn Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_ACTION_REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// `ErrorMessage`: the three-part failure message of `error::UserMessage`, as an answer carries
/// it (data-model.md §4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorMessage {
    pub failed: String,
    pub unchanged: String,
    pub next: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl ErrorMessage {
    pub fn to_user_message(&self) -> UserMessage {
        UserMessage {
            failed: self.failed.clone(),
            unchanged: self.unchanged.clone(),
            next: self.next.clone(),
            detail: self.detail.clone(),
        }
    }
}

impl RequestError {
    /// The message of the answer to a request that is not served (contracts/cli.md §4).
    pub fn message(&self) -> ErrorMessage {
        let (failed, next) = match self {
            Self::Malformed => (
                "malformed request".to_string(),
                "write the request as described in contracts/control-channel.md",
            ),
            Self::UnknownVerb { verb } => (
                format!("unknown verb \"{verb}\""),
                "use list, output, send, spawn, or stop",
            ),
        };
        ErrorMessage {
            failed,
            unchanged: "nothing was changed".to_string(),
            next: next.to_string(),
            detail: None,
        }
    }
}

/// The messages of the answers to an `output` request that names no readable session
/// (contracts/cli.md §4). `unchanged` is always `nothing was changed`.
impl ErrorMessage {
    fn unchanged(failed: String, next: &str, detail: Option<String>) -> Self {
        Self {
            failed,
            unchanged: "nothing was changed".to_string(),
            next: next.to_string(),
            detail,
        }
    }

    /// No session matches `argument`, shown as given without control characters.
    pub fn unknown_session(argument: &str) -> Self {
        Self::unchanged(
            format!("no session matches \"{}\"", printable(argument)),
            "run oxherd ctl list to see the session names",
            None,
        )
    }

    /// `argument` matches every one of `candidates`, one detail line each.
    pub fn ambiguous_session(argument: &str, candidates: &[Candidate]) -> Self {
        let detail = candidates
            .iter()
            .map(|candidate| {
                if candidate.project.is_empty() {
                    candidate.session.clone()
                } else {
                    format!(
                        "{}/{} ({})",
                        candidate.project, candidate.session, candidate.path
                    )
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        Self::unchanged(
            format!("\"{}\" matches more than one session", printable(argument)),
            "name it as <project>/<session> or <project directory>/<session>",
            Some(detail),
        )
    }

    /// The host did not return the screen of `session` (a failed call or a missing handle).
    pub fn screen_unreadable(session: &str) -> Self {
        Self::unchanged(
            format!("the screen of {session} could not be read"),
            "run the command again",
            None,
        )
    }

    /// The host no longer holds the final output of the Exited `session`.
    pub fn output_gone(session: &str) -> Self {
        Self::unchanged(
            format!("the final output of {session} is no longer available"),
            "run oxherd ctl list to see the current sessions",
            None,
        )
    }
}

/// The messages the `ctl` client prints for itself (contracts/cli.md §4.1). They are not answers
/// of the manager and hold no prompt text.
impl ErrorMessage {
    /// An action got no answer in [`CTL_TIMEOUT`]: the manager may have acted before it stopped
    /// (CA-15, FR-009).
    pub fn manager_did_not_answer() -> Self {
        Self {
            failed: "the manager did not answer".to_string(),
            unchanged: "the action may still have been carried out".to_string(),
            next: "run oxherd ctl list to check, then run the command again if needed".to_string(),
            detail: None,
        }
    }

    /// The encoded request is over [`MAX_ACTION_REQUEST_BYTES`] and was not written (C-19).
    pub fn prompt_too_large() -> Self {
        Self::unsent(
            "the prompt is too large to send".to_string(),
            "shorten the prompt to at most 50000 characters",
            None,
        )
    }
}

/// The messages of the answers to a `send` request that is not carried out (contracts/cli.md
/// §4.2). `unchanged` is always `nothing was sent`, and no builder takes prompt text (CA-14).
impl ErrorMessage {
    /// `self` with the `unchanged` part of a `send` refusal. It turns the 021 messages for an
    /// unknown or ambiguous session into the ones of `send`.
    pub fn nothing_sent(mut self) -> Self {
        self.unchanged = "nothing was sent".to_string();
        self
    }

    fn unsent(failed: String, next: &str, detail: Option<String>) -> Self {
        Self::unchanged(failed, next, detail).nothing_sent()
    }

    /// `session` is an Unassigned session, whose readiness oxherd cannot know.
    pub fn unassigned_session(session: &str) -> Self {
        Self::unsent(
            format!("{session} was not started by oxherd"),
            "send the prompt from inside the session; oxherd does not know when it is ready",
            None,
        )
    }

    /// The prompt broke `rule`, the text of a prompt rule such as "is empty".
    pub fn bad_prompt(rule: &PromptRefusal) -> Self {
        Self::unsent(
            format!("the prompt {rule}"),
            "fix the prompt, then run the command again",
            None,
        )
    }

    /// `session` is being stopped.
    pub fn session_stopping(session: &str) -> Self {
        Self::unsent(
            format!("{session} is being stopped"),
            "start a new session with oxherd ctl spawn",
            None,
        )
    }

    /// `session` has ended, or its host no longer holds it.
    pub fn session_ended(session: &str) -> Self {
        Self::unsent(
            format!("the session {session} has ended"),
            "run oxherd ctl list to see the live sessions",
            None,
        )
    }

    /// `session` already holds a prompt for when it is ready.
    pub fn prompt_already_held(session: &str) -> Self {
        Self::unsent(
            format!("{session} already holds a prompt for when it is ready"),
            "wait until the session is idle, then run the command again",
            None,
        )
    }

    /// The prompt for `session` could not be saved as its pending prompt; `detail` is the save
    /// error text.
    pub fn prompt_not_saved(session: &str, detail: &str) -> Self {
        Self::unsent(
            format!("the prompt for {session} could not be held"),
            "check the oxherd folder, then run the command again",
            Some(detail.to_string()),
        )
    }

    /// The host did not take the prompt for `session`; `detail` is the host's reason.
    pub fn prompt_host_failed(session: &str, detail: &str) -> Self {
        Self::unsent(
            format!("the prompt could not be sent to {session}"),
            "run the command again; if it keeps failing, restart oxherd",
            Some(detail.to_string()),
        )
    }
}

/// The refusals of the main session's handle (feature 023, contracts/cli.md §2).
impl ErrorMessage {
    /// `send` named the main session.
    pub fn main_session_send() -> Self {
        Self::unsent(
            format!(
                "{MAIN_HANDLE} is the main session; it cannot be sent to through the control interface"
            ),
            "attach to Main in oxherd to talk to the main session",
            None,
        )
    }

    /// `stop` named the main session.
    pub fn main_session_stop() -> Self {
        Self::unstopped(
            format!(
                "{MAIN_HANDLE} is the main session; it cannot be stopped through the control interface"
            ),
            "attach to Main in oxherd and exit its agent, or turn main_session off in Settings",
            None,
        )
    }
}

/// The messages of the answers to a `stop` request that does not start a stop (contracts/cli.md
/// §4.4). `unchanged` is always `the session is unchanged`. `session_ended` and the 021 messages
/// for an unknown or ambiguous session are reused through [`ErrorMessage::session_unchanged`].
impl ErrorMessage {
    /// `self` with the `unchanged` part of a `stop` refusal.
    pub fn session_unchanged(mut self) -> Self {
        self.unchanged = "the session is unchanged".to_string();
        self
    }

    fn unstopped(failed: String, next: &str, detail: Option<String>) -> Self {
        Self::unchanged(failed, next, detail).session_unchanged()
    }

    /// The host could not be asked whether `session` still runs; `detail` is its reason.
    pub fn stop_host_failed(session: &str, detail: &str) -> Self {
        Self::unstopped(
            format!("the stop of {session} did not start: the session host could not be asked"),
            "run the command again; if it keeps failing, restart oxherd",
            Some(detail.to_string()),
        )
    }

    /// The end signal to `session` could not be sent; `detail` is the OS reason.
    pub fn stop_signal_failed(session: &str, detail: &str) -> Self {
        Self::unstopped(
            format!("the stop of {session} did not start: the end signal could not be sent"),
            "run the command again",
            Some(detail.to_string()),
        )
    }
}

/// The messages of the answers to a `spawn` request that does not create a session
/// (contracts/cli.md §4.3). `unchanged` is `nothing was created`, except where something that the
/// attempt made could not be removed again: then it names what remains (FR-014). No builder takes
/// prompt text (CA-14).
impl ErrorMessage {
    fn uncreated(failed: String, next: &str, detail: Option<String>) -> Self {
        Self::unchanged(failed, next, detail).nothing_created()
    }

    /// `self` with the `unchanged` part of a `spawn` refusal.
    fn nothing_created(mut self) -> Self {
        self.unchanged = "nothing was created".to_string();
        self
    }

    /// `unchanged` for a failure after the attempt made something: `remains` names what is still
    /// there, or is `None` when everything was undone.
    fn leaving(mut self, remains: Option<&str>) -> Self {
        if let Some(remains) = remains {
            self.unchanged = remains.to_string();
        }
        self
    }

    /// The lines of `detail` as one text, or none when there are no lines.
    fn detail_text(lines: &[String]) -> Option<String> {
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// No project matches `argument`, shown as given without control characters.
    pub fn unknown_project(argument: &str) -> Self {
        Self::uncreated(
            format!("no project matches \"{}\"", printable(argument)),
            "run oxherd ctl list to see the project names",
            None,
        )
    }

    /// `argument` matches every project of `paths`, one directory per detail line.
    pub fn ambiguous_project(argument: &str, paths: &[String]) -> Self {
        Self::uncreated(
            format!("\"{}\" matches more than one project", printable(argument)),
            "name the project by its directory",
            Some(paths.join("\n")),
        )
    }

    /// The initial prompt broke `rule`, the text of a prompt rule such as "is empty".
    pub fn bad_initial_prompt(rule: &PromptRefusal) -> Self {
        Self::uncreated(
            format!("the initial prompt {rule}"),
            "fix the prompt, or leave out --prompt",
            None,
        )
    }

    /// The directory of `project` is gone; `reason` is the OS text when the check could not tell.
    pub fn project_missing(project: &str, reason: Option<&str>) -> Self {
        let state = if reason.is_some() {
            "could not be checked"
        } else {
            "is missing"
        };
        Self::uncreated(
            format!("the directory of project {} {state}", printable(project)),
            "restore the directory, or remove the project on the main screen",
            reason.map(str::to_string),
        )
    }

    /// No session tool is installed; `names` are the display names of the tools that could be.
    pub fn no_tool_installed(names: &[&str]) -> Self {
        Self::uncreated(
            "no agent tool is installed".to_string(),
            &format!("install {}", names.join(" or ")),
            None,
        )
    }

    /// `argument` is not one of the `installed` tool values.
    pub fn tool_not_installed(argument: &str, installed: &[&str]) -> Self {
        Self::uncreated(
            format!("the tool \"{}\" is not installed", printable(argument)),
            &format!("use --tool with one of: {}", installed.join(", ")),
            None,
        )
    }

    /// `limit` sessions are not Exited already.
    pub fn session_limit(limit: usize) -> Self {
        Self::uncreated(
            format!("the session limit of {limit} is reached"),
            "stop a session, or raise the session limit in the settings on the main screen",
            None,
        )
    }

    /// The name broke the rule `error` says.
    pub fn invalid_name(error: &SessionNameError) -> Self {
        let text = error.to_string();
        let rule = text.strip_prefix("Name ").unwrap_or(&text);
        let rule = rule.strip_suffix('.').unwrap_or(rule);
        Self::uncreated(format!("the name {rule}"), "choose another name", None)
    }

    /// The workspace of `session` could not be created. `detail` is what failed and the verbatim
    /// text of git or the OS, and `remains` names what undoing the attempt could not remove.
    pub fn workspace_failed(session: &str, detail: &[String], remains: Option<&str>) -> Self {
        Self::uncreated(
            format!("the workspace for {session} could not be created"),
            "fix the cause, or run again with --no-isolation",
            Self::detail_text(detail),
        )
        .leaving(remains)
    }

    /// The host did not start `session`. `detail` is the host's reason and the rollback lines,
    /// and `remains` names what could not be removed.
    pub fn session_host_failed(session: &str, detail: &[String], remains: Option<&str>) -> Self {
        Self::uncreated(
            format!("the session {session} could not be started"),
            "run the command again; if it keeps failing, restart oxherd",
            Self::detail_text(detail),
        )
        .leaving(remains)
    }

    /// The record of `session` could not be saved. `detail` is the save error and the rollback
    /// lines, and `remains` names what could not be removed.
    pub fn session_not_saved(session: &str, detail: &[String], remains: Option<&str>) -> Self {
        Self::uncreated(
            format!("the session {session} could not be saved"),
            "check the oxherd folder, then run the command again",
            Self::detail_text(detail),
        )
        .leaving(remains)
    }
}

/// `text` without control characters, so it can go into a message.
fn printable(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_control())
        .collect()
}

impl From<&UserMessage> for ErrorMessage {
    fn from(message: &UserMessage) -> Self {
        Self {
            failed: message.failed.clone(),
            unchanged: message.unchanged.clone(),
            next: message.next.clone(),
            detail: message.detail.clone(),
        }
    }
}

/// `Answer`: what the manager writes to `responses/<id>.json` (data-model.md §4). `document` is
/// present exactly when `ok`, `error` exactly when not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    #[serde(default = "answer_version")]
    pub version: u64,
    pub id: RequestId,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorMessage>,
}

fn answer_version() -> u64 {
    VERSION
}

impl Answer {
    pub fn ok(id: RequestId, document: Value) -> Self {
        Self {
            version: VERSION,
            id,
            ok: true,
            document: Some(document),
            error: None,
        }
    }

    pub fn failed(id: RequestId, error: ErrorMessage) -> Self {
        Self {
            version: VERSION,
            id,
            ok: false,
            document: None,
            error: Some(error),
        }
    }

    /// The bytes the manager writes: one compact JSON object.
    pub fn encode(&self) -> Vec<u8> {
        // A document and a message hold only strings, numbers, booleans, and nulls under string
        // keys, which always serialize.
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// Read an answer. Unknown fields are ignored; an answer whose `ok` contradicts its
    /// `document` and `error`, or whose id is not valid, does not decode.
    pub fn decode(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let answer: Self = serde_json::from_slice(bytes)?;
        let consistent = if answer.ok {
            answer.document.is_some()
        } else {
            answer.error.is_some()
        };
        if consistent {
            Ok(answer)
        } else {
            Err(serde::de::Error::custom(
                "the answer does not match its `ok`",
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::FixedClock;
    use crate::sessions::name::validate_session_name;
    use std::time::{Duration, UNIX_EPOCH};

    fn clock() -> FixedClock {
        FixedClock(UNIX_EPOCH + Duration::from_nanos(1_797_239_287_000_000_000))
    }

    // ---- RequestId (data-model.md §2) ----

    #[test]
    fn a_built_id_is_pid_unix_nanos_and_four_hex() {
        let id = RequestId::new(&clock());
        let parts: Vec<&str> = id.as_str().split('-').collect();
        assert_eq!(parts.len(), 3, "{id:?}");
        assert_eq!(parts[0], std::process::id().to_string());
        assert_eq!(parts[1], "1797239287000000000");
        assert_eq!(parts[2].len(), 4);
        assert!(parts[2].chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn a_built_id_is_a_valid_id() {
        let id = RequestId::new(&clock());
        assert_eq!(RequestId::parse(id.as_str()), Some(id));
    }

    #[test]
    fn a_time_before_the_epoch_still_builds_a_valid_id() {
        let id = RequestId::new(&FixedClock(UNIX_EPOCH - Duration::from_secs(1)));
        assert!(RequestId::parse(id.as_str()).is_some(), "{id:?}");
    }

    #[test]
    fn ids_are_letters_digits_and_hyphens_of_one_to_64_characters() {
        for valid in ["a", "A-9", "4242-1797239287000000000-a1b2", &"x".repeat(64)] {
            assert!(RequestId::parse(valid).is_some(), "{valid}");
        }
        for invalid in [
            "",
            &"x".repeat(65),
            "a/b",
            "../x",
            "a.json",
            "a b",
            "a_b",
            "é",
            "a\n",
        ] {
            assert_eq!(RequestId::parse(invalid), None, "{invalid:?}");
        }
    }

    // ---- Request (data-model.md §2, contracts/documents.md §1) ----

    fn parse(text: &str) -> Result<Request, RequestError> {
        Request::parse(text.as_bytes())
    }

    fn verb_of(text: &str) -> RequestVerb {
        parse(text).unwrap().verb
    }

    #[test]
    fn a_list_request_parses() {
        let request = parse(r#"{"version": 1, "verb": "list"}"#).unwrap();
        assert_eq!(request.verb, RequestVerb::List);
        assert_eq!(request.version, 1);
    }

    #[test]
    fn an_output_request_parses_with_its_session() {
        assert_eq!(
            verb_of(r#"{"version":1,"verb":"output","session":"web/fix"}"#),
            RequestVerb::Output {
                session: "web/fix".to_string()
            }
        );
    }

    #[test]
    fn the_session_of_a_list_request_is_ignored() {
        assert_eq!(verb_of(r#"{"verb":"list","session":7}"#), RequestVerb::List);
    }

    #[test]
    fn the_version_is_not_checked_and_unknown_fields_are_ignored() {
        for text in [
            r#"{"version": 2, "verb": "list", "extra": [1]}"#,
            r#"{"version": "x", "verb": "list"}"#,
            r#"{"verb": "list"}"#,
        ] {
            let request = parse(text).unwrap();
            assert_eq!(request.verb, RequestVerb::List, "{text}");
            assert_eq!(request.version, 1, "{text}");
        }
    }

    #[test]
    fn a_send_request_parses_with_its_session_and_prompt() {
        assert_eq!(
            verb_of(r#"{"version":1,"verb":"send","session":"api/fix","prompt":"yes","x":1}"#),
            RequestVerb::Send {
                session: "api/fix".to_string(),
                prompt: "yes".to_string()
            }
        );
    }

    #[test]
    fn an_empty_prompt_of_a_send_request_is_not_malformed() {
        assert_eq!(
            verb_of(r#"{"verb":"send","session":"s","prompt":""}"#),
            RequestVerb::Send {
                session: "s".to_string(),
                prompt: String::new()
            }
        );
    }

    #[test]
    fn a_spawn_request_with_only_its_required_fields_takes_the_defaults() {
        assert_eq!(
            verb_of(r#"{"verb":"spawn","project":"api","name":"fix-login"}"#),
            RequestVerb::Spawn {
                project: "api".to_string(),
                name: "fix-login".to_string(),
                tool: None,
                isolation: true,
                prompt: None,
            }
        );
    }

    #[test]
    fn a_spawn_request_carries_every_optional_field() {
        let text = r#"{"version":1,"verb":"spawn","project":"/home/u/src/api","name":"quick-look",
            "tool":"antigravity","isolation":false,"prompt":"read the README"}"#;
        assert_eq!(
            verb_of(text),
            RequestVerb::Spawn {
                project: "/home/u/src/api".to_string(),
                name: "quick-look".to_string(),
                tool: Some("antigravity".to_string()),
                isolation: false,
                prompt: Some("read the README".to_string()),
            }
        );
    }

    #[test]
    fn an_unknown_tool_an_empty_prompt_and_an_empty_name_are_not_malformed() {
        assert_eq!(
            verb_of(r#"{"verb":"spawn","project":"p","name":"","tool":"vim","prompt":""}"#),
            RequestVerb::Spawn {
                project: "p".to_string(),
                name: String::new(),
                tool: Some("vim".to_string()),
                isolation: true,
                prompt: Some(String::new()),
            }
        );
    }

    #[test]
    fn a_stop_request_parses_with_its_session() {
        assert_eq!(
            verb_of(r#"{"version":1,"verb":"stop","session":"fix-login"}"#),
            RequestVerb::Stop {
                session: "fix-login".to_string()
            }
        );
    }

    #[test]
    fn a_request_over_the_cap_of_its_verb_is_malformed() {
        // send and spawn: 262,144 bytes; every other verb: 65,536 bytes.
        let pad = |body: &str, size: usize| format!("{body}{}", " ".repeat(size - body.len()));
        let send = r#"{"verb":"send","session":"s","prompt":"p"}"#;
        let spawn = r#"{"verb":"spawn","project":"p","name":"n"}"#;
        for body in [send, spawn] {
            assert!(
                parse(&pad(body, MAX_ACTION_REQUEST_BYTES)).is_ok(),
                "{body}"
            );
            let over = format!("{}x", pad(body, MAX_ACTION_REQUEST_BYTES));
            assert_eq!(parse(&over), Err(RequestError::Malformed), "{body}");
        }
        for body in [
            r#"{"verb":"list"}"#,
            r#"{"verb":"output","session":"s"}"#,
            r#"{"verb":"stop","session":"s"}"#,
        ] {
            assert!(parse(&pad(body, MAX_REQUEST_BYTES)).is_ok(), "{body}");
            let over = format!("{}x", pad(body, MAX_REQUEST_BYTES));
            assert_eq!(parse(&over), Err(RequestError::Malformed), "{body}");
        }
        // A verb that is not known has the smaller cap, so it is malformed, not unknown.
        let unknown = pad(r#"{"verb":"delete"}"#, MAX_REQUEST_BYTES + 1);
        assert_eq!(parse(&unknown), Err(RequestError::Malformed));
    }

    #[test]
    fn a_request_over_the_largest_cap_is_malformed_for_every_verb() {
        let padding = " ".repeat(MAX_ACTION_REQUEST_BYTES);
        for body in [
            r#"{"verb":"send","session":"s","prompt":"p"}"#,
            r#"{"verb":"list"}"#,
        ] {
            assert_eq!(
                parse(&format!("{body}{padding}")),
                Err(RequestError::Malformed),
                "{body}"
            );
        }
    }

    #[test]
    fn a_request_that_is_not_utf8_is_malformed() {
        let bytes = b"{\"verb\":\"list\",\"x\":\"\xff\"}";
        assert_eq!(Request::parse(bytes), Err(RequestError::Malformed));
    }

    #[test]
    fn a_request_that_is_not_a_json_object_is_malformed() {
        for text in ["", "not json", "[]", "\"list\"", "42", "null", "{\"verb\":"] {
            assert_eq!(parse(text), Err(RequestError::Malformed), "{text:?}");
        }
    }

    #[test]
    fn a_missing_or_non_string_verb_is_malformed() {
        for text in [
            "{}",
            r#"{"verb": null}"#,
            r#"{"verb": 1}"#,
            r#"{"verb": ["list"]}"#,
        ] {
            assert_eq!(parse(text), Err(RequestError::Malformed), "{text}");
        }
    }

    #[test]
    fn a_required_field_that_is_missing_or_of_another_type_is_malformed() {
        for text in [
            r#"{"verb":"output"}"#,
            r#"{"verb":"output","session":null}"#,
            r#"{"verb":"output","session":3}"#,
            r#"{"verb":"send","prompt":"p"}"#,
            r#"{"verb":"send","session":"s"}"#,
            r#"{"verb":"send","session":3,"prompt":"p"}"#,
            r#"{"verb":"send","session":"s","prompt":["p"]}"#,
            r#"{"verb":"spawn","name":"n"}"#,
            r#"{"verb":"spawn","project":"p"}"#,
            r#"{"verb":"spawn","project":1,"name":"n"}"#,
            r#"{"verb":"spawn","project":"p","name":false}"#,
            r#"{"verb":"stop"}"#,
            r#"{"verb":"stop","session":null}"#,
            r#"{"verb":"stop","session":{}}"#,
        ] {
            assert_eq!(parse(text), Err(RequestError::Malformed), "{text}");
        }
    }

    #[test]
    fn an_optional_field_of_spawn_with_another_type_is_malformed() {
        for text in [
            r#"{"verb":"spawn","project":"p","name":"n","tool":1}"#,
            r#"{"verb":"spawn","project":"p","name":"n","isolation":"no"}"#,
            r#"{"verb":"spawn","project":"p","name":"n","isolation":0}"#,
            r#"{"verb":"spawn","project":"p","name":"n","prompt":true}"#,
        ] {
            assert_eq!(parse(text), Err(RequestError::Malformed), "{text}");
        }
    }

    #[test]
    fn another_verb_is_an_unknown_verb() {
        for verb in ["delete", "cleanup", "Stop", ""] {
            assert_eq!(
                parse(&format!(r#"{{"verb":"{verb}"}}"#)),
                Err(RequestError::UnknownVerb {
                    verb: verb.to_string()
                })
            );
        }
    }

    #[test]
    fn validation_stops_at_the_first_failure() {
        // Not an object comes before the verb; a missing field comes before an unknown verb
        // only for the five known verbs.
        assert_eq!(parse("[\"verb\"]"), Err(RequestError::Malformed));
        assert_eq!(
            parse(r#"{"verb":"stop","session":null}"#),
            Err(RequestError::Malformed)
        );
        assert_eq!(
            parse(r#"{"verb":"delete","session":null}"#),
            Err(RequestError::UnknownVerb {
                verb: "delete".to_string()
            })
        );
        assert_eq!(
            parse(r#"{"verb":"output","session":null}"#),
            Err(RequestError::Malformed)
        );
    }

    #[test]
    fn the_verb_of_an_unknown_verb_loses_control_characters_and_is_cut_to_64() {
        let text = format!(r#"{{"verb":"a\u0000b\nc\u001b[31m{}"}}"#, "z".repeat(100));
        let Err(RequestError::UnknownVerb { verb }) = parse(&text) else {
            panic!("expected an unknown verb");
        };
        assert!(!verb.chars().any(char::is_control), "{verb:?}");
        assert_eq!(verb.chars().count(), 64);
        assert!(verb.starts_with("abc[31m"));
    }

    #[test]
    fn a_built_request_parses_back_for_all_five_verbs() {
        let text = "say \"hi\"\nline two\ttab é ü 日本 $(x) `y`";
        let requests = [
            Request::list(),
            Request::output(text),
            Request::send(text, text),
            Request::spawn(text, text, Some(text), false, Some(text)),
            Request::spawn("p", "n", None, true, None),
            Request::stop(text),
        ];
        for request in requests {
            assert_eq!(Request::parse(&request.encode()), Ok(request));
        }
    }

    #[test]
    fn a_built_request_writes_non_ascii_as_raw_utf8_and_omits_absent_options() {
        let encoded = String::from_utf8(Request::send("é", "日本").encode()).unwrap_or_default();
        assert!(
            encoded.contains("日本") && encoded.contains('é'),
            "{encoded}"
        );
        let spawn: Value =
            serde_json::from_slice(&Request::spawn("p", "n", None, true, None).encode()).unwrap();
        assert_eq!(
            spawn,
            serde_json::json!({"version":1,"verb":"spawn","project":"p","name":"n"})
        );
        let no_isolation: Value = serde_json::from_slice(
            &Request::spawn("p", "n", Some("claude"), false, Some("go")).encode(),
        )
        .unwrap();
        assert_eq!(
            no_isolation,
            serde_json::json!({
                "version":1,"verb":"spawn","project":"p","name":"n",
                "tool":"claude","isolation":false,"prompt":"go"
            })
        );
    }

    #[test]
    fn the_debug_text_of_a_request_never_holds_the_prompt() {
        let secret = "hunter2-secret-prompt";
        for request in [
            Request::send("s", secret),
            Request::spawn("p", "n", None, true, Some(secret)),
        ] {
            assert!(!format!("{request:?}").contains(secret), "{request:?}");
            assert!(!format!("{:?}", request.verb).contains(secret));
        }
    }

    #[test]
    fn a_capped_read_stops_one_byte_past_the_cap() {
        let big = vec![b'a'; MAX_ACTION_REQUEST_BYTES * 2];
        let bytes = read_capped(&mut big.as_slice()).unwrap();
        assert_eq!(bytes.len(), MAX_ACTION_REQUEST_BYTES + 1);
        let small = read_capped(&mut &b"{}"[..]).unwrap();
        assert_eq!(small, b"{}");
    }

    // ---- ErrorMessage for `send` (contracts/cli.md §4.2) ----

    fn parts(message: &ErrorMessage) -> (&str, &str, &str, Option<&str>) {
        (
            &message.failed,
            &message.unchanged,
            &message.next,
            message.detail.as_deref(),
        )
    }

    #[test]
    fn send_messages_say_nothing_was_sent() {
        let candidate = Candidate {
            project: "web".to_string(),
            session: "a".to_string(),
            path: "/p/web".to_string(),
        };
        let messages = [
            ErrorMessage::unknown_session("x").nothing_sent(),
            ErrorMessage::ambiguous_session("x", &[candidate]).nothing_sent(),
            ErrorMessage::unassigned_session("oxherd-7"),
            ErrorMessage::bad_prompt(&prompt::accept("").unwrap_err()),
            ErrorMessage::session_stopping("web/a"),
            ErrorMessage::session_ended("web/a"),
            ErrorMessage::prompt_already_held("web/a"),
            ErrorMessage::prompt_not_saved("web/a", "disk full"),
            ErrorMessage::prompt_host_failed("web/a", "no server"),
        ];
        for message in &messages {
            assert_eq!(message.unchanged, "nothing was sent", "{message:?}");
        }
    }

    #[test]
    fn send_messages_have_the_texts_of_the_contract() {
        let session = ErrorMessage::unassigned_session("oxherd-7");
        assert_eq!(
            parts(&session),
            (
                "oxherd-7 was not started by oxherd",
                "nothing was sent",
                "send the prompt from inside the session; oxherd does not know when it is ready",
                None
            )
        );
        let empty = ErrorMessage::bad_prompt(&prompt::accept("  ").unwrap_err());
        assert_eq!(empty.failed, "the prompt is empty");
        assert_eq!(empty.next, "fix the prompt, then run the command again");
        let long = ErrorMessage::bad_prompt(&prompt::accept(&"a".repeat(50_001)).unwrap_err());
        assert_eq!(long.failed, "the prompt is longer than 50000 characters");
        let control = ErrorMessage::bad_prompt(&prompt::accept("a\u{1b}b").unwrap_err());
        assert_eq!(control.failed, "the prompt contains a control character");
        assert_eq!(
            ErrorMessage::session_stopping("web/a").failed,
            "web/a is being stopped"
        );
        assert_eq!(
            ErrorMessage::session_ended("web/a").failed,
            "the session web/a has ended"
        );
        assert_eq!(
            ErrorMessage::prompt_already_held("web/a").failed,
            "web/a already holds a prompt for when it is ready"
        );
        let saved = ErrorMessage::prompt_not_saved("web/a", "disk full");
        assert_eq!(saved.failed, "the prompt for web/a could not be held");
        assert_eq!(saved.detail.as_deref(), Some("disk full"));
        let host = ErrorMessage::prompt_host_failed("web/a", "no server");
        assert_eq!(host.failed, "the prompt could not be sent to web/a");
        assert_eq!(host.detail.as_deref(), Some("no server"));
    }

    #[test]
    fn stop_messages_say_the_session_is_unchanged() {
        let candidate = Candidate {
            project: "web".to_string(),
            session: "a".to_string(),
            path: "/p/web".to_string(),
        };
        let messages = [
            ErrorMessage::unknown_session("x").session_unchanged(),
            ErrorMessage::ambiguous_session("x", &[candidate]).session_unchanged(),
            ErrorMessage::session_ended("web/a").session_unchanged(),
            ErrorMessage::stop_host_failed("web/a", "no server"),
            ErrorMessage::stop_signal_failed("web/a", "no permission"),
        ];
        for message in &messages {
            assert_eq!(message.unchanged, "the session is unchanged", "{message:?}");
        }
    }

    #[test]
    fn stop_messages_have_the_texts_of_the_contract() {
        let ended = ErrorMessage::session_ended("web/a").session_unchanged();
        assert_eq!(
            parts(&ended),
            (
                "the session web/a has ended",
                "the session is unchanged",
                "run oxherd ctl list to see the live sessions",
                None
            )
        );
        let host = ErrorMessage::stop_host_failed("web/a", "no server");
        assert_eq!(
            parts(&host),
            (
                "the stop of web/a did not start: the session host could not be asked",
                "the session is unchanged",
                "run the command again; if it keeps failing, restart oxherd",
                Some("no server")
            )
        );
        let signal = ErrorMessage::stop_signal_failed("web/a", "no permission");
        assert_eq!(
            parts(&signal),
            (
                "the stop of web/a did not start: the end signal could not be sent",
                "the session is unchanged",
                "run the command again",
                Some("no permission")
            )
        );
    }

    #[test]
    fn a_prompt_refusal_message_never_holds_the_text() {
        let text = "secret-token \u{1b} more";
        let message = ErrorMessage::bad_prompt(&prompt::accept(text).unwrap_err());
        let shown = format!("{message:?} {}", message.failed);
        assert!(!shown.contains("secret-token"), "{shown}");
    }

    // ---- spawn messages (contracts/cli.md §4.3) ----

    #[test]
    fn the_spawn_refusals_say_what_failed_that_nothing_was_created_and_what_next() {
        let paths = ["/a/web".to_string(), "/b/web".to_string()];
        let name = |raw: &str| validate_session_name(raw, ["web"]).unwrap_err();
        let cases = [
            (
                ErrorMessage::unknown_project("ap\u{1b}i"),
                "no project matches \"api\"",
                "run oxherd ctl list to see the project names",
                None,
            ),
            (
                ErrorMessage::ambiguous_project("web", &paths),
                "\"web\" matches more than one project",
                "name the project by its directory",
                Some("/a/web\n/b/web"),
            ),
            (
                ErrorMessage::bad_initial_prompt(&prompt::accept("").unwrap_err()),
                "the initial prompt is empty",
                "fix the prompt, or leave out --prompt",
                None,
            ),
            (
                ErrorMessage::project_missing("api", None),
                "the directory of project api is missing",
                "restore the directory, or remove the project on the main screen",
                None,
            ),
            (
                ErrorMessage::project_missing("api", Some("Permission denied (os error 13)")),
                "the directory of project api could not be checked",
                "restore the directory, or remove the project on the main screen",
                Some("Permission denied (os error 13)"),
            ),
            (
                ErrorMessage::no_tool_installed(&["Tool One", "Tool Two"]),
                "no agent tool is installed",
                "install Tool One or Tool Two",
                None,
            ),
            (
                ErrorMessage::tool_not_installed("vim", &["claude", "antigravity"]),
                "the tool \"vim\" is not installed",
                "use --tool with one of: claude, antigravity",
                None,
            ),
            (
                ErrorMessage::session_limit(10),
                "the session limit of 10 is reached",
                "stop a session, or raise the session limit in the settings on the main screen",
                None,
            ),
            (
                ErrorMessage::invalid_name(&name("")),
                "the name is required",
                "choose another name",
                None,
            ),
            (
                ErrorMessage::invalid_name(&name("a b")),
                "the name may contain only letters, digits, and hyphens",
                "choose another name",
                None,
            ),
            (
                ErrorMessage::invalid_name(&name("web")),
                "the name \"web\" already exists in this project (names ignore letter case)",
                "choose another name",
                None,
            ),
        ];
        for (message, failed, next, detail) in cases {
            assert_eq!(message.failed, failed);
            assert_eq!(message.unchanged, "nothing was created", "{failed}");
            assert_eq!(message.next, next, "{failed}");
            assert_eq!(message.detail.as_deref(), detail, "{failed}");
        }
    }

    #[test]
    fn a_creation_failure_names_what_remains_only_when_something_does() {
        let detail = ["the branch exists".to_string(), "fatal: x".to_string()];
        let clean = ErrorMessage::workspace_failed("api/fix", &detail, None);
        assert_eq!(
            clean.failed,
            "the workspace for api/fix could not be created"
        );
        assert_eq!(clean.unchanged, "nothing was created");
        assert_eq!(
            clean.next,
            "fix the cause, or run again with --no-isolation"
        );
        assert_eq!(clean.detail.as_deref(), Some("the branch exists\nfatal: x"));
        let left = ErrorMessage::workspace_failed("api/fix", &detail, Some("branch b remains"));
        assert_eq!(left.unchanged, "branch b remains");
        let host = ErrorMessage::session_host_failed("api/fix", &[], Some("folder /w remains"));
        assert_eq!(host.failed, "the session api/fix could not be started");
        assert_eq!(host.unchanged, "folder /w remains");
        assert_eq!(host.detail, None);
        let saved = ErrorMessage::session_not_saved("api/fix", &["disk full".to_string()], None);
        assert_eq!(saved.failed, "the session api/fix could not be saved");
        assert_eq!(saved.unchanged, "nothing was created");
        assert_eq!(
            saved.next,
            "check the oxherd folder, then run the command again"
        );
        assert_eq!(saved.detail.as_deref(), Some("disk full"));
    }

    #[test]
    fn an_initial_prompt_refusal_never_holds_the_text() {
        let message = ErrorMessage::bad_initial_prompt(
            &prompt::accept("secret-token \u{1b} more").unwrap_err(),
        );
        let shown = format!("{message:?}");
        assert!(!shown.contains("secret-token"), "{shown}");
    }

    // ---- Answer (data-model.md §4) ----

    fn id() -> RequestId {
        RequestId::parse("4242-1797239287000000000-a1b2").unwrap()
    }

    #[test]
    fn an_ok_answer_round_trips() {
        let answer = Answer::ok(id(), serde_json::json!({"version": 1, "projects": []}));
        let decoded = Answer::decode(&answer.encode()).unwrap();
        assert_eq!(decoded, answer);
        assert!(decoded.ok);
        assert_eq!(decoded.error, None);
    }

    #[test]
    fn an_error_answer_round_trips_with_and_without_detail() {
        for detail in [None, Some("web/a (/p/web)\nweb/b (/p/web)".to_string())] {
            let error = ErrorMessage {
                failed: "no session matches \"x\"".to_string(),
                unchanged: "nothing was changed".to_string(),
                next: "run oxherd ctl list to see the session names".to_string(),
                detail,
            };
            let answer = Answer::failed(id(), error);
            let decoded = Answer::decode(&answer.encode()).unwrap();
            assert_eq!(decoded, answer);
            assert!(!decoded.ok);
            assert_eq!(decoded.document, None);
        }
    }

    #[test]
    fn the_encoded_forms_match_the_contract() {
        let ok: serde_json::Value =
            serde_json::from_slice(&Answer::ok(id(), serde_json::json!({"a": 1})).encode())
                .unwrap();
        assert_eq!(
            ok,
            serde_json::json!({
                "version": 1,
                "id": "4242-1797239287000000000-a1b2",
                "ok": true,
                "document": {"a": 1},
            })
        );
        let error = ErrorMessage {
            failed: "f".to_string(),
            unchanged: "u".to_string(),
            next: "n".to_string(),
            detail: None,
        };
        let failed: serde_json::Value =
            serde_json::from_slice(&Answer::failed(id(), error).encode()).unwrap();
        assert_eq!(
            failed,
            serde_json::json!({
                "version": 1,
                "id": "4242-1797239287000000000-a1b2",
                "ok": false,
                "error": {"failed": "f", "unchanged": "u", "next": "n"},
            })
        );
    }

    #[test]
    fn an_answer_that_contradicts_itself_or_has_a_bad_id_does_not_decode() {
        for text in [
            "",
            "not json",
            r#"{"version":1,"id":"a","ok":true}"#,
            r#"{"version":1,"id":"a","ok":false}"#,
            r#"{"version":1,"id":"a/b","ok":true,"document":{}}"#,
            r#"{"version":1,"ok":true,"document":{}}"#,
        ] {
            assert!(Answer::decode(text.as_bytes()).is_err(), "{text:?}");
        }
    }

    #[test]
    fn unknown_fields_of_an_answer_are_ignored() {
        let text = r#"{"version":2,"id":"a","ok":true,"document":{},"later":1}"#;
        assert!(Answer::decode(text.as_bytes()).is_ok());
    }

    #[test]
    fn an_error_message_converts_to_and_from_a_user_message() {
        let message = ErrorMessage {
            failed: "f".to_string(),
            unchanged: "u".to_string(),
            next: "n".to_string(),
            detail: Some("d".to_string()),
        };
        let user = message.to_user_message();
        assert_eq!(
            user.render(),
            "error: f\nunchanged: u\nnext: n\ndetail:\nd\n"
        );
        assert_eq!(ErrorMessage::from(&user), message);
    }

    #[test]
    fn the_main_session_refusal_of_send_has_the_contract_text() {
        let user = ErrorMessage::main_session_send().to_user_message();
        assert_eq!(
            user.render(),
            "error: oxherd-main is the main session; it cannot be sent to through the control interface\n\
             unchanged: nothing was sent\n\
             next: attach to Main in oxherd to talk to the main session\n"
        );
    }

    #[test]
    fn the_main_session_refusal_of_stop_has_the_contract_text() {
        let user = ErrorMessage::main_session_stop().to_user_message();
        assert_eq!(
            user.render(),
            "error: oxherd-main is the main session; it cannot be stopped through the control interface\n\
             unchanged: the session is unchanged\n\
             next: attach to Main in oxherd and exit its agent, or turn main_session off in Settings\n"
        );
    }
}
