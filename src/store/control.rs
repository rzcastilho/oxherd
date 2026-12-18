//! The control folder: requests in, answers out, and the files of both.
//!
//! Every file operation on `control/requests` and `control/responses`, deletions included, is
//! here: the architecture guard allows `remove_file` only under `src/store/`. The manager side is
//! [`ControlInbox`]; the `ctl` side is [`Mailbox`] (data-model.md §9, research CR-04).

use std::ffi::OsStr;
use std::fmt::Debug;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{StateLocation, no_hook, write_atomic};
use crate::control::{CONTROL_EXPIRY, RequestId, read_capped};

/// The suffix of a request or an answer file.
const SUFFIX: &str = ".json";
/// The suffix of a file that [`write_atomic`] has not renamed yet.
const TEMP_SUFFIX: &str = ".json.tmp";

/// One request the manager has to answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub id: RequestId,
    /// At most `MAX_ACTION_REQUEST_BYTES` + 1 bytes of the file, whatever the verb, or why it
    /// could not be read.
    pub bytes: Result<Vec<u8>, io::ErrorKind>,
}

/// What one [`ControlInbox::check`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InboxScan {
    /// Oldest first.
    pub pending: Vec<Pending>,
    /// How many files with a bad name this check deleted.
    pub bad_names: usize,
}

/// The manager's side of the control folder.
pub trait ControlInbox: Debug {
    /// Delete what is older than [`CONTROL_EXPIRY`] before `now`, delete bad names, drop requests
    /// that already have an answer, and return up to `max` of the rest, oldest first by
    /// modification time, then by id. Nothing is returned for a folder that cannot be listed.
    fn check(&mut self, now: SystemTime, max: usize) -> InboxScan;

    /// Write the answer to `id`, then delete its request. An error means no answer was written,
    /// and the request stays.
    fn answer(&mut self, id: &RequestId, bytes: &[u8]) -> io::Result<()>;

    /// Delete the request `id`; a request that is gone is fine. The manager uses it for an action
    /// whose answer could not be written, so the action is never served twice (research CA-20).
    fn discard(&mut self, id: &RequestId) -> io::Result<()>;
}

/// The `ctl` side of the control folder.
pub trait Mailbox {
    /// Make the control folders exist: a missing one is created with mode `0700`; an existing one
    /// keeps its mode.
    fn prepare(&mut self) -> io::Result<()>;

    /// Write the request to `id`.
    fn submit(&mut self, id: &RequestId, bytes: &[u8]) -> io::Result<()>;

    /// Read the answer to `id`, then delete it; `None` when there is none yet.
    fn take_answer(&mut self, id: &RequestId) -> io::Result<Option<Vec<u8>>>;

    /// Delete the request `id`. A request that is gone is fine.
    fn withdraw(&mut self, id: &RequestId) -> io::Result<()>;

    /// The `control` folder, for the message of a request that could not be handed over.
    fn control_dir(&self) -> PathBuf;
}

/// The file name of `id`'s request or answer.
fn file_name(id: &RequestId) -> String {
    format!("{}{SUFFIX}", id.as_str())
}

/// What a name in `requests/` is.
enum Name {
    Request(RequestId),
    /// A request on its way: left alone until it expires.
    Temp,
    Bad,
}

fn classify(name: &OsStr) -> Name {
    let Some(name) = name.to_str() else {
        return Name::Bad;
    };
    let valid = |stem: &str| RequestId::parse(stem);
    if name.strip_suffix(TEMP_SUFFIX).and_then(valid).is_some() {
        return Name::Temp;
    }
    match name.strip_suffix(SUFFIX).and_then(valid) {
        Some(id) => Name::Request(id),
        None => Name::Bad,
    }
}

/// Delete `path`; a file that is gone is a success.
fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

/// The real inbox: the folders under `~/.oxherd/control`.
#[derive(Debug, Clone)]
pub struct ControlDir {
    requests: PathBuf,
    responses: PathBuf,
}

impl ControlDir {
    pub fn new(location: &StateLocation) -> Self {
        Self {
            requests: location.requests.clone(),
            responses: location.responses.clone(),
        }
    }

    /// Both sides recreate a folder that disappears while they run (contracts/control-channel.md
    /// §1). A failure shows up as an empty listing.
    fn ensure_folders(&self) {
        for dir in [&self.requests, &self.responses] {
            let _ = DirBuilder::new().recursive(true).mode(0o700).create(dir);
        }
    }

    /// Delete every file older than [`CONTROL_EXPIRY`] in both folders, temp files included. No
    /// answer, no entry (data-model.md §10).
    fn expire(&self, now: SystemTime) {
        for dir in [&self.requests, &self.responses] {
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(meta) = entry.metadata() else { continue };
                if !meta.is_file() {
                    continue;
                }
                let expired = meta
                    .modified()
                    .ok()
                    .and_then(|modified| now.duration_since(modified).ok())
                    .is_some_and(|age| age > CONTROL_EXPIRY);
                if expired {
                    let _ = remove(&entry.path());
                }
            }
        }
    }

    fn read(&self, id: &RequestId) -> Option<Pending> {
        let read = File::open(self.requests.join(file_name(id)))
            .and_then(|mut file| read_capped(&mut file));
        match read {
            // The client withdrew the request after the listing.
            Err(err) if err.kind() == io::ErrorKind::NotFound => None,
            Err(err) => Some(Pending {
                id: id.clone(),
                bytes: Err(err.kind()),
            }),
            Ok(bytes) => Some(Pending {
                id: id.clone(),
                bytes: Ok(bytes),
            }),
        }
    }
}

impl ControlInbox for ControlDir {
    fn check(&mut self, now: SystemTime, max: usize) -> InboxScan {
        self.ensure_folders();
        self.expire(now);
        let mut scan = InboxScan::default();
        let Ok(entries) = fs::read_dir(&self.requests) else {
            return scan;
        };
        let mut requests = Vec::new();
        for entry in entries.flatten() {
            // A folder, a link, or any other entry that is not a plain file is not ours.
            if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
                continue;
            }
            match classify(&entry.file_name()) {
                Name::Request(id) => {
                    let modified = entry
                        .metadata()
                        .and_then(|meta| meta.modified())
                        .unwrap_or(UNIX_EPOCH);
                    requests.push((modified, id));
                }
                Name::Temp => {}
                Name::Bad => {
                    if remove(&entry.path()).is_ok() {
                        scan.bad_names += 1;
                    }
                }
            }
        }
        requests.sort_by(|(a_time, a_id), (b_time, b_id)| {
            a_time
                .cmp(b_time)
                .then_with(|| a_id.as_str().cmp(b_id.as_str()))
        });
        for (_, id) in requests {
            if scan.pending.len() >= max {
                break;
            }
            // Answered already, and the manager stopped before it deleted the request: one answer
            // only (research CR-09).
            if self.responses.join(file_name(&id)).exists() {
                let _ = remove(&self.requests.join(file_name(&id)));
                continue;
            }
            scan.pending.extend(self.read(&id));
        }
        scan
    }

    fn answer(&mut self, id: &RequestId, bytes: &[u8]) -> io::Result<()> {
        write_atomic(&self.responses, &file_name(id), bytes, &mut no_hook)?;
        // The answer is out. A request that stays is dropped by the next check, because its
        // answer exists.
        let _ = remove(&self.requests.join(file_name(id)));
        Ok(())
    }

    fn discard(&mut self, id: &RequestId) -> io::Result<()> {
        remove(&self.requests.join(file_name(id)))
    }
}

/// The real mailbox of the `ctl` command.
#[derive(Debug, Clone)]
pub struct ClientMailbox {
    root: PathBuf,
    control: PathBuf,
    requests: PathBuf,
    responses: PathBuf,
}

impl ClientMailbox {
    pub fn new(location: &StateLocation) -> Self {
        Self {
            root: location.root.clone(),
            control: location.control.clone(),
            requests: location.requests.clone(),
            responses: location.responses.clone(),
        }
    }
}

impl Mailbox for ClientMailbox {
    fn prepare(&mut self) -> io::Result<()> {
        for dir in [&self.root, &self.control, &self.requests, &self.responses] {
            match fs::metadata(dir) {
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::NotADirectory,
                        "exists and is not a directory",
                    ));
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound => {
                    match DirBuilder::new().mode(0o700).create(dir) {
                        Err(err) if err.kind() != io::ErrorKind::AlreadyExists => {
                            return Err(err);
                        }
                        Err(_) => {}
                        // The creation mode is filtered by the umask; make it exactly 0700.
                        Ok(()) => fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?,
                    }
                }
                Err(err) => return Err(err),
            }
        }
        Ok(())
    }

    fn submit(&mut self, id: &RequestId, bytes: &[u8]) -> io::Result<()> {
        write_atomic(&self.requests, &file_name(id), bytes, &mut no_hook)
    }

    fn take_answer(&mut self, id: &RequestId) -> io::Result<Option<Vec<u8>>> {
        let path = self.responses.join(file_name(id));
        let bytes = match OpenOptions::new().read(true).open(&path) {
            Ok(mut file) => {
                let mut bytes = Vec::new();
                io::Read::read_to_end(&mut file, &mut bytes)?;
                bytes
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err),
        };
        remove(&path)?;
        Ok(Some(bytes))
    }

    fn withdraw(&mut self, id: &RequestId) -> io::Result<()> {
        remove(&self.requests.join(file_name(id)))
    }

    fn control_dir(&self) -> PathBuf {
        self.control.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{CONTROL_BATCH, MAX_ACTION_REQUEST_BYTES};
    use crate::store::{StateLocation, prepare_dir};
    use std::fs::{self, File};
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, UNIX_EPOCH};

    const NOW_SECONDS: u64 = 1_800_000_000;

    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(NOW_SECONDS)
    }

    fn mode_of(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn id(text: &str) -> RequestId {
        RequestId::parse(text).unwrap()
    }

    /// Prepared control folders under a temp root.
    fn prepared() -> (tempfile::TempDir, StateLocation) {
        let tmp = tempfile::tempdir().unwrap();
        let location = StateLocation::new(tmp.path().join(".oxherd"));
        prepare_dir(&location).unwrap();
        (tmp, location)
    }

    /// Writes `dir/name` and sets its modification time `age_seconds` before `now()`.
    fn put(dir: &Path, name: &str, bytes: &[u8], age_seconds: u64) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, bytes).unwrap();
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(now() - Duration::from_secs(age_seconds))
            .unwrap();
        path
    }

    fn ids(scan: &InboxScan) -> Vec<&str> {
        scan.pending.iter().map(|p| p.id.as_str()).collect()
    }

    // ---- ControlDir::check ----

    #[test]
    fn a_request_is_returned_with_its_bytes() {
        let (_tmp, location) = prepared();
        put(&location.requests, "a1.json", b"{\"verb\":\"list\"}", 1);
        let scan = ControlDir::new(&location).check(now(), CONTROL_BATCH);
        assert_eq!(ids(&scan), ["a1"]);
        assert_eq!(scan.pending[0].bytes, Ok(b"{\"verb\":\"list\"}".to_vec()));
        assert_eq!(scan.bad_names, 0);
        assert!(location.requests.join("a1.json").exists(), "check keeps it");
    }

    #[test]
    fn requests_and_answers_older_than_60_seconds_are_deleted_unanswered() {
        let (_tmp, location) = prepared();
        let old_request = put(&location.requests, "old.json", b"{}", 61);
        let old_answer = put(&location.responses, "gone.json", b"{}", 61);
        let kept_request = put(&location.requests, "edge.json", b"{}", 60);
        let kept_answer = put(&location.responses, "fresh.json", b"{}", 5);
        let mut inbox = ControlDir::new(&location);
        let scan = inbox.check(now(), CONTROL_BATCH);
        assert_eq!(ids(&scan), ["edge"], "exactly 60 s is not expired");
        assert_eq!(scan.bad_names, 0, "an expired file is not a bad name");
        assert!(!old_request.exists());
        assert!(!old_answer.exists());
        assert!(kept_request.exists());
        assert!(kept_answer.exists());
    }

    #[test]
    fn temp_files_expire_like_the_rest_and_a_fresh_one_is_left_alone() {
        let (_tmp, location) = prepared();
        let stale = put(&location.requests, "a.json.tmp", b"{", 61);
        let fresh = put(&location.requests, "b.json.tmp", b"{", 1);
        let stale_answer = put(&location.responses, "c.json.tmp", b"{", 61);
        let scan = ControlDir::new(&location).check(now(), CONTROL_BATCH);
        assert!(scan.pending.is_empty());
        assert_eq!(scan.bad_names, 0);
        assert!(!stale.exists());
        assert!(!stale_answer.exists());
        assert!(fresh.exists());
    }

    #[test]
    fn bad_names_are_deleted_and_counted() {
        let (_tmp, location) = prepared();
        let bad = [
            "notes.txt",
            "a.json.bak",
            "has space.json",
            "a_b.json",
            ".json",
            "..json",
            "é.json",
        ];
        for name in bad {
            put(&location.requests, name, b"x", 1);
        }
        put(
            &location.requests,
            &format!("{}.json", "x".repeat(65)),
            b"x",
            1,
        );
        put(&location.requests, "ok.json", b"{}", 1);
        let scan = ControlDir::new(&location).check(now(), CONTROL_BATCH);
        assert_eq!(ids(&scan), ["ok"]);
        assert_eq!(scan.bad_names, bad.len() + 1);
        let left: Vec<_> = fs::read_dir(&location.requests)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(left, ["ok.json"]);
    }

    #[test]
    fn directories_and_links_are_ignored_and_never_counted() {
        let (tmp, location) = prepared();
        fs::create_dir(location.requests.join("folder")).unwrap();
        fs::create_dir(location.requests.join("dir.json")).unwrap();
        let target = tmp.path().join("target.json");
        fs::write(&target, b"{}").unwrap();
        std::os::unix::fs::symlink(&target, location.requests.join("link.json")).unwrap();
        let scan = ControlDir::new(&location).check(now(), CONTROL_BATCH);
        assert!(scan.pending.is_empty());
        assert_eq!(scan.bad_names, 0);
        assert!(location.requests.join("folder").is_dir());
        assert!(location.requests.join("dir.json").is_dir());
        assert!(target.exists());
    }

    #[test]
    fn requests_come_oldest_first_by_modification_time_then_by_id() {
        let (_tmp, location) = prepared();
        put(&location.requests, "c.json", b"{}", 5);
        put(&location.requests, "b.json", b"{}", 5);
        put(&location.requests, "z.json", b"{}", 30);
        put(&location.requests, "a.json", b"{}", 1);
        let scan = ControlDir::new(&location).check(now(), CONTROL_BATCH);
        assert_eq!(ids(&scan), ["z", "b", "c", "a"]);
    }

    #[test]
    fn at_most_the_batch_is_returned_and_the_rest_waits_for_the_next_check() {
        let (_tmp, location) = prepared();
        for number in 0..(CONTROL_BATCH + 4) {
            let age = 40 - number as u64;
            put(
                &location.requests,
                &format!("r{number:02}.json"),
                b"{}",
                age,
            );
        }
        let mut inbox = ControlDir::new(&location);
        let first = inbox.check(now(), CONTROL_BATCH);
        assert_eq!(first.pending.len(), CONTROL_BATCH);
        assert_eq!(first.pending[0].id.as_str(), "r00", "oldest first");
        assert_eq!(first.pending[CONTROL_BATCH - 1].id.as_str(), "r15");
        for pending in &first.pending {
            inbox.answer(&pending.id, b"{}").unwrap();
        }
        let second = inbox.check(now(), CONTROL_BATCH);
        assert_eq!(ids(&second), ["r16", "r17", "r18", "r19"]);
    }

    #[test]
    fn a_smaller_max_is_honored() {
        let (_tmp, location) = prepared();
        for name in ["a.json", "b.json", "c.json"] {
            put(&location.requests, name, b"{}", 1);
        }
        let scan = ControlDir::new(&location).check(now(), 2);
        assert_eq!(scan.pending.len(), 2);
    }

    /// The bound is the one of the biggest verb and does not depend on the verb (CA-03,
    /// contracts/control-channel.md §1): the manager reads 262,145 bytes of any request file.
    #[test]
    fn a_read_stops_one_byte_past_the_action_request_cap_whatever_the_verb() {
        let (_tmp, location) = prepared();
        for (name, body) in [
            ("list.json", r#"{"verb":"list"}"#),
            ("send.json", r#"{"verb":"send","session":"s","prompt":"p"}"#),
            ("spawn.json", r#"{"verb":"spawn","project":"p","name":"n"}"#),
        ] {
            let mut bytes = body.as_bytes().to_vec();
            bytes.resize(MAX_ACTION_REQUEST_BYTES * 3, b' ');
            put(&location.requests, name, &bytes, 1);
        }
        let scan = ControlDir::new(&location).check(now(), CONTROL_BATCH);
        assert_eq!(scan.pending.len(), 3);
        for pending in &scan.pending {
            assert_eq!(
                pending.bytes.as_ref().unwrap().len(),
                MAX_ACTION_REQUEST_BYTES + 1
            );
        }
    }

    /// US7-2 and US7-4: an oversize request file is read to the bound and no further, is
    /// malformed whatever its verb allows, and does not stop the next request from being read.
    #[test]
    fn an_oversize_request_is_read_to_the_bound_is_malformed_and_the_next_one_is_read() {
        use crate::control::{MAX_REQUEST_BYTES, Request, RequestError};

        let (_tmp, location) = prepared();
        for (name, body, size, age) in [
            (
                "a-send.json",
                r#"{"verb":"send","session":"s","prompt":"p"}"#,
                MAX_ACTION_REQUEST_BYTES + 1,
                4,
            ),
            (
                "b-stop.json",
                r#"{"verb":"stop","session":"s"}"#,
                MAX_REQUEST_BYTES + 1,
                3,
            ),
            ("c-list.json", r#"{"verb":"list"}"#, 100 * 1024, 2),
        ] {
            let mut bytes = body.as_bytes().to_vec();
            bytes.resize(size, b' ');
            put(&location.requests, name, &bytes, age);
        }
        put(&location.requests, "d-valid.json", br#"{"verb":"list"}"#, 1);

        let scan = ControlDir::new(&location).check(now(), CONTROL_BATCH);
        assert_eq!(ids(&scan), ["a-send", "b-stop", "c-list", "d-valid"]);
        for pending in &scan.pending {
            let bytes = pending.bytes.as_ref().unwrap();
            assert!(bytes.len() <= MAX_ACTION_REQUEST_BYTES + 1);
            let parsed = Request::parse(bytes);
            match pending.id.as_str() {
                // Exactly one byte over the cap of its verb, and over the cap of every verb.
                "a-send" => assert_eq!(bytes.len(), MAX_ACTION_REQUEST_BYTES + 1),
                _ => assert!(bytes.len() <= MAX_ACTION_REQUEST_BYTES),
            }
            match pending.id.as_str() {
                "d-valid" => assert!(parsed.is_ok()),
                _ => assert_eq!(parsed.unwrap_err(), RequestError::Malformed),
            }
        }
    }

    #[test]
    fn a_request_of_exactly_the_action_cap_is_read_whole() {
        let (_tmp, location) = prepared();
        put(
            &location.requests,
            "full.json",
            &vec![b'a'; MAX_ACTION_REQUEST_BYTES],
            1,
        );
        let scan = ControlDir::new(&location).check(now(), CONTROL_BATCH);
        assert_eq!(
            scan.pending[0].bytes.as_ref().unwrap().len(),
            MAX_ACTION_REQUEST_BYTES
        );
    }

    #[test]
    fn discard_deletes_the_request_and_leaves_the_others() {
        let (_tmp, location) = prepared();
        let gone = put(&location.requests, "gone.json", b"{}", 1);
        let kept = put(&location.requests, "kept.json", b"{}", 1);
        let mut inbox = ControlDir::new(&location);
        inbox.discard(&id("gone")).unwrap();
        assert!(!gone.exists());
        assert!(kept.exists());
        assert_eq!(ids(&inbox.check(now(), CONTROL_BATCH)), ["kept"]);
    }

    #[test]
    fn discard_succeeds_when_the_request_is_absent() {
        let (_tmp, location) = prepared();
        let mut inbox = ControlDir::new(&location);
        inbox.discard(&id("never-there")).unwrap();
        let path = put(&location.requests, "once.json", b"{}", 1);
        inbox.discard(&id("once")).unwrap();
        inbox.discard(&id("once")).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn discard_leaves_an_answer_that_was_written() {
        let (_tmp, location) = prepared();
        put(&location.requests, "a.json", b"{}", 1);
        let answer = put(&location.responses, "a.json", b"answer", 1);
        ControlDir::new(&location).discard(&id("a")).unwrap();
        assert_eq!(fs::read(answer).unwrap(), b"answer");
    }

    #[test]
    fn a_request_that_is_kept_is_returned_again_but_a_discarded_one_is_not() {
        // A read whose answer could not be written stays for the next check (021); an action
        // that was carried out is discarded so it is never served twice (CA-20).
        let (_tmp, location) = prepared();
        put(&location.requests, "read.json", b"{}", 1);
        put(&location.requests, "act.json", b"{}", 2);
        let mut inbox = ControlDir::new(&location);
        assert_eq!(ids(&inbox.check(now(), CONTROL_BATCH)), ["act", "read"]);
        inbox.discard(&id("act")).unwrap();
        assert_eq!(ids(&inbox.check(now(), CONTROL_BATCH)), ["read"]);
    }

    #[test]
    fn a_request_with_an_answer_is_deleted_without_a_second_answer() {
        let (_tmp, location) = prepared();
        let request = put(&location.requests, "done.json", b"{\"verb\":\"list\"}", 2);
        let answer = put(&location.responses, "done.json", b"first answer", 1);
        put(&location.requests, "next.json", b"{}", 1);
        let scan = ControlDir::new(&location).check(now(), CONTROL_BATCH);
        assert_eq!(ids(&scan), ["next"]);
        assert!(!request.exists());
        assert_eq!(fs::read(answer).unwrap(), b"first answer");
    }

    #[test]
    fn a_stop_between_the_answer_and_the_delete_gives_exactly_one_answer() {
        let (_tmp, location) = prepared();
        put(&location.requests, "a.json", b"{}", 1);
        let mut inbox = ControlDir::new(&location);
        let scan = inbox.check(now(), CONTROL_BATCH);
        // The manager wrote the answer and stopped before it deleted the request.
        put(&location.responses, "a.json", b"answer", 1);
        assert_eq!(scan.pending.len(), 1);
        let again = ControlDir::new(&location).check(now(), CONTROL_BATCH);
        assert!(again.pending.is_empty());
        assert!(!location.requests.join("a.json").exists());
        assert_eq!(
            fs::read(location.responses.join("a.json")).unwrap(),
            b"answer"
        );
    }

    #[test]
    fn a_request_that_cannot_be_read_comes_back_with_the_problem() {
        let (_tmp, location) = prepared();
        let path = put(&location.requests, "locked.json", b"{}", 1);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        let scan = ControlDir::new(&location).check(now(), CONTROL_BATCH);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        // A user who bypasses permission checks (root) can read it anyway.
        if let Ok(bytes) = &scan.pending[0].bytes {
            assert_eq!(bytes, b"{}");
            return;
        }
        assert_eq!(scan.pending[0].bytes, Err(io::ErrorKind::PermissionDenied));
        assert!(
            path.exists(),
            "an unreadable request is left for the next check"
        );
    }

    #[test]
    fn a_folder_that_cannot_be_listed_gives_an_empty_check() {
        let tmp = tempfile::tempdir().unwrap();
        let location = StateLocation::new(tmp.path().join(".oxherd"));
        fs::create_dir_all(&location.control).unwrap();
        fs::write(&location.requests, b"not a folder").unwrap();
        let scan = ControlDir::new(&location).check(now(), CONTROL_BATCH);
        assert!(scan.pending.is_empty());
        assert_eq!(scan.bad_names, 0);
    }

    #[test]
    fn a_folder_that_disappeared_is_made_again_0700() {
        let tmp = tempfile::tempdir().unwrap();
        let location = StateLocation::new(tmp.path().join(".oxherd"));
        let scan = ControlDir::new(&location).check(now(), CONTROL_BATCH);
        assert!(scan.pending.is_empty());
        assert_eq!(mode_of(&location.requests), 0o700);
        assert_eq!(mode_of(&location.responses), 0o700);
    }

    // ---- ControlDir::answer ----

    #[test]
    fn an_answer_is_written_then_the_request_is_deleted() {
        let (_tmp, location) = prepared();
        let request = put(&location.requests, "a.json", b"{}", 1);
        ControlDir::new(&location)
            .answer(&id("a"), b"{\"ok\":true}")
            .unwrap();
        let answer = location.responses.join("a.json");
        assert_eq!(fs::read(&answer).unwrap(), b"{\"ok\":true}");
        assert_eq!(mode_of(&answer), 0o600);
        assert!(!location.responses.join("a.json.tmp").exists());
        assert!(!request.exists());
    }

    #[test]
    fn a_failed_answer_write_leaves_the_request() {
        let (_tmp, location) = prepared();
        let request = put(&location.requests, "a.json", b"{}", 1);
        fs::remove_dir_all(&location.responses).unwrap();
        fs::write(&location.responses, b"not a folder").unwrap();
        let result = ControlDir::new(&location).answer(&id("a"), b"{}");
        assert!(result.is_err());
        assert!(request.exists());
    }

    #[test]
    fn answering_a_request_that_is_already_gone_is_fine() {
        let (_tmp, location) = prepared();
        ControlDir::new(&location).answer(&id("a"), b"{}").unwrap();
        assert!(location.responses.join("a.json").exists());
    }

    // ---- ClientMailbox ----

    #[test]
    fn prepare_creates_missing_folders_0700() {
        let tmp = tempfile::tempdir().unwrap();
        let location = StateLocation::new(tmp.path().join(".oxherd"));
        ClientMailbox::new(&location).prepare().unwrap();
        for folder in [
            &location.root,
            &location.control,
            &location.requests,
            &location.responses,
        ] {
            assert_eq!(mode_of(folder), 0o700, "{folder:?}");
        }
    }

    #[test]
    fn prepare_never_changes_the_mode_of_an_existing_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let location = StateLocation::new(tmp.path().join(".oxherd"));
        fs::create_dir_all(&location.requests).unwrap();
        for (folder, mode) in [
            (&location.root, 0o755),
            (&location.control, 0o750),
            (&location.requests, 0o777),
        ] {
            fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
        }
        ClientMailbox::new(&location).prepare().unwrap();
        assert_eq!(mode_of(&location.root), 0o755);
        assert_eq!(mode_of(&location.control), 0o750);
        assert_eq!(mode_of(&location.requests), 0o777);
        assert_eq!(
            mode_of(&location.responses),
            0o700,
            "the missing one is made"
        );
    }

    #[test]
    fn prepare_fails_when_a_folder_is_a_file() {
        let tmp = tempfile::tempdir().unwrap();
        let location = StateLocation::new(tmp.path().join(".oxherd"));
        fs::create_dir_all(&location.control).unwrap();
        fs::write(&location.requests, b"x").unwrap();
        assert!(ClientMailbox::new(&location).prepare().is_err());
    }

    #[test]
    fn a_submitted_request_is_a_complete_0600_file_the_manager_finds() {
        let (_tmp, location) = prepared();
        let mut mailbox = ClientMailbox::new(&location);
        mailbox.submit(&id("a1"), b"{\"verb\":\"list\"}").unwrap();
        let path = location.requests.join("a1.json");
        assert_eq!(fs::read(&path).unwrap(), b"{\"verb\":\"list\"}");
        assert_eq!(mode_of(&path), 0o600);
        assert!(!location.requests.join("a1.json.tmp").exists());
        let seen = ControlDir::new(&location).check(SystemTime::now(), CONTROL_BATCH);
        assert_eq!(ids(&seen), ["a1"]);
    }

    #[test]
    fn take_answer_reads_then_deletes_and_is_none_when_absent() {
        let (_tmp, location) = prepared();
        let mut mailbox = ClientMailbox::new(&location);
        assert_eq!(mailbox.take_answer(&id("a")).unwrap(), None);
        write_atomic(&location.responses, "a.json", b"answer", &mut no_hook).unwrap();
        assert_eq!(
            mailbox.take_answer(&id("a")).unwrap(),
            Some(b"answer".to_vec())
        );
        assert!(!location.responses.join("a.json").exists());
        assert_eq!(mailbox.take_answer(&id("a")).unwrap(), None);
    }

    #[test]
    fn take_answer_reads_only_its_own_id() {
        let (_tmp, location) = prepared();
        write_atomic(&location.responses, "other.json", b"x", &mut no_hook).unwrap();
        let mut mailbox = ClientMailbox::new(&location);
        assert_eq!(mailbox.take_answer(&id("mine")).unwrap(), None);
        assert!(location.responses.join("other.json").exists());
    }

    #[test]
    fn withdraw_deletes_the_request_and_an_absent_one_is_fine() {
        let (_tmp, location) = prepared();
        let mut mailbox = ClientMailbox::new(&location);
        mailbox.submit(&id("a"), b"{}").unwrap();
        mailbox.withdraw(&id("a")).unwrap();
        assert!(!location.requests.join("a.json").exists());
        mailbox.withdraw(&id("a")).unwrap();
    }
}
