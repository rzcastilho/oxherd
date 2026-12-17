//! The control interface: `oxherd ctl list` and `oxherd ctl output` over the control folder.

pub mod args;
pub mod client;
pub mod documents;
pub mod resolve;

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read};
use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::clock::Clock;
use crate::error::UserMessage;
use resolve::Candidate;

/// Requests the manager answers in one control check (data-model.md §11).
pub const CONTROL_BATCH: usize = 16;
/// The most bytes of a request that are accepted (data-model.md §11).
pub const MAX_REQUEST_BYTES: usize = 65_536;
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

/// The verbs a manager knows (data-model.md §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestVerb {
    List,
    Output,
}

/// `Request`: what the client writes to `requests/<id>.json` (data-model.md §3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Always 1: another value in a file is read as 1.
    pub version: u64,
    pub verb: RequestVerb,
    /// The session argument; present exactly for `output`.
    pub session: Option<String>,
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
    pub fn list() -> Self {
        Self {
            version: VERSION,
            verb: RequestVerb::List,
            session: None,
        }
    }

    pub fn output(session: &str) -> Self {
        Self {
            version: VERSION,
            verb: RequestVerb::Output,
            session: Some(session.to_string()),
        }
    }

    /// The bytes the client writes.
    pub fn encode(&self) -> Vec<u8> {
        let mut body = serde_json::json!({
            "version": self.version,
            "verb": match self.verb {
                RequestVerb::List => "list",
                RequestVerb::Output => "output",
            },
        });
        if let (Some(session), Some(object)) = (&self.session, body.as_object_mut()) {
            object.insert("session".to_string(), Value::String(session.clone()));
        }
        body.to_string().into_bytes()
    }

    /// Validate `bytes` in the order of contracts/documents.md §1; the first failure wins.
    /// `bytes` come from [`read_capped`], so one more than the cap means "too big".
    pub fn parse(bytes: &[u8]) -> Result<Self, RequestError> {
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err(RequestError::Malformed);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| RequestError::Malformed)?;
        let Ok(Value::Object(object)) = serde_json::from_str::<Value>(text) else {
            return Err(RequestError::Malformed);
        };
        let Some(Value::String(verb)) = object.get("verb") else {
            return Err(RequestError::Malformed);
        };
        match verb.as_str() {
            "list" => Ok(Self::list()),
            "output" => match object.get("session") {
                Some(Value::String(session)) => Ok(Self::output(session)),
                _ => Err(RequestError::Malformed),
            },
            other => Err(RequestError::UnknownVerb {
                verb: other
                    .chars()
                    .filter(|character| !character.is_control())
                    .take(VERB_TEXT_LIMIT)
                    .collect(),
            }),
        }
    }
}

/// Read at most [`MAX_REQUEST_BYTES`] + 1 bytes, so memory stays bounded whatever the file size
/// (research CR-07).
pub fn read_capped(reader: &mut dyn Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_REQUEST_BYTES as u64 + 1)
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
            Self::UnknownVerb { verb } => {
                (format!("unknown verb \"{verb}\""), "use list or output")
            }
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

    // ---- Request (data-model.md §3, contracts/documents.md §1) ----

    fn parse(text: &str) -> Result<Request, RequestError> {
        Request::parse(text.as_bytes())
    }

    #[test]
    fn a_list_request_parses() {
        let request = parse(r#"{"version": 1, "verb": "list"}"#).unwrap();
        assert_eq!(request.verb, RequestVerb::List);
        assert_eq!(request.session, None);
        assert_eq!(request.version, 1);
    }

    #[test]
    fn an_output_request_parses_with_its_session() {
        let request = parse(r#"{"version":1,"verb":"output","session":"web/fix"}"#).unwrap();
        assert_eq!(request.verb, RequestVerb::Output);
        assert_eq!(request.session.as_deref(), Some("web/fix"));
    }

    #[test]
    fn the_session_of_a_list_request_is_ignored() {
        let request = parse(r#"{"verb":"list","session":7}"#).unwrap();
        assert_eq!(request.verb, RequestVerb::List);
        assert_eq!(request.session, None);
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
    fn a_request_over_the_size_cap_is_malformed() {
        let padding = " ".repeat(MAX_REQUEST_BYTES);
        let text = format!(r#"{{"verb":"list"}}{padding}"#);
        assert!(text.len() > MAX_REQUEST_BYTES);
        assert_eq!(parse(&text), Err(RequestError::Malformed));
    }

    #[test]
    fn a_request_of_exactly_the_cap_is_read() {
        let body = r#"{"verb":"list"}"#;
        let text = format!("{body}{}", " ".repeat(MAX_REQUEST_BYTES - body.len()));
        assert_eq!(text.len(), MAX_REQUEST_BYTES);
        assert_eq!(parse(&text).unwrap().verb, RequestVerb::List);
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
    fn an_output_request_without_a_string_session_is_malformed() {
        for text in [
            r#"{"verb":"output"}"#,
            r#"{"verb":"output","session":null}"#,
            r#"{"verb":"output","session":3}"#,
        ] {
            assert_eq!(parse(text), Err(RequestError::Malformed), "{text}");
        }
    }

    #[test]
    fn another_verb_is_an_unknown_verb() {
        assert_eq!(
            parse(r#"{"verb":"stop"}"#),
            Err(RequestError::UnknownVerb {
                verb: "stop".to_string()
            })
        );
    }

    #[test]
    fn validation_stops_at_the_first_failure() {
        // Not an object comes before the verb; a missing session comes before an unknown verb
        // only for the verb `output`.
        assert_eq!(parse("[\"verb\"]"), Err(RequestError::Malformed));
        assert_eq!(
            parse(r#"{"verb":"stop","session":null}"#),
            Err(RequestError::UnknownVerb {
                verb: "stop".to_string()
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
    fn a_built_request_parses_back() {
        let list = Request::list();
        assert_eq!(Request::parse(&list.encode()), Ok(list));
        let output = Request::output("web/fix \"x\"\n");
        assert_eq!(Request::parse(&output.encode()), Ok(output));
    }

    #[test]
    fn a_capped_read_stops_one_byte_past_the_cap() {
        let big = vec![b'a'; MAX_REQUEST_BYTES * 2];
        let bytes = read_capped(&mut big.as_slice()).unwrap();
        assert_eq!(bytes.len(), MAX_REQUEST_BYTES + 1);
        let small = read_capped(&mut &b"{}"[..]).unwrap();
        assert_eq!(small, b"{}");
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
}
