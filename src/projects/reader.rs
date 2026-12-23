//! Directory reads for completion, run off the key path and answered through a channel.

use std::fmt::Debug;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use super::probe::{DirListing, DirProbe};

/// The most raw entries one read returns.
pub const READ_LIMIT: usize = 5_000;
/// How long the app waits for a read before it reports a timeout.
pub const COMPLETION_TIMEOUT: Duration = Duration::from_secs(2);
/// How often the app polls a pending read.
pub const READ_POLL: Duration = Duration::from_millis(25);

/// One directory to list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadRequest {
    /// Unique per read, from a counter on the app.
    pub id: u64,
    /// The resolved absolute directory.
    pub dir: PathBuf,
    pub limit: usize,
}

/// A successful read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadAnswer {
    /// `dir` canonicalized once; `None` when that failed, so no candidate is marked.
    pub canonical: Option<PathBuf>,
    pub listing: DirListing,
}

/// The result of one read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadOutcome {
    /// The `id` of the request it answers.
    pub id: u64,
    /// `Err` holds the OS error text of the listing, verbatim.
    pub result: Result<ReadAnswer, String>,
}

/// Runs one read at a time without blocking the caller.
pub trait DirReader: Debug {
    /// Starts one read. The caller only calls it when `busy()` is false.
    fn start(&mut self, request: ReadRequest);
    /// The outcome of the read, once; `None` while it runs or when none was started.
    fn poll(&mut self) -> Option<ReadOutcome>;
    /// A read was started and its outcome was not taken yet, also after the app's deadline.
    fn busy(&self) -> bool;
}

/// The production reader: one short thread per read over a shared probe.
#[derive(Debug)]
pub struct ThreadDirReader {
    probe: Arc<dyn DirProbe + Send + Sync>,
    pending: Option<Receiver<ReadOutcome>>,
}

impl ThreadDirReader {
    pub fn new(probe: Arc<dyn DirProbe + Send + Sync>) -> Self {
        Self {
            probe,
            pending: None,
        }
    }

    /// Blocks until the read answers or `ceiling` passes. For tests only.
    #[cfg(test)]
    fn wait_outcome(&mut self, ceiling: Duration) -> Option<ReadOutcome> {
        let outcome = self.pending.as_ref()?.recv_timeout(ceiling).ok();
        if outcome.is_some() {
            self.pending = None;
        }
        outcome
    }
}

impl DirReader for ThreadDirReader {
    fn start(&mut self, request: ReadRequest) {
        let (sender, receiver) = mpsc::channel();
        let probe = Arc::clone(&self.probe);
        thread::spawn(move || {
            let canonical = probe.canonicalize(&request.dir).ok();
            let result = probe
                .read_entries(&request.dir, request.limit)
                .map(|listing| ReadAnswer { canonical, listing })
                .map_err(|error| error.to_string());
            // The receiver is gone when the app dropped the read: nobody wants the answer.
            let _ = sender.send(ReadOutcome {
                id: request.id,
                result,
            });
        });
        self.pending = Some(receiver);
    }

    fn poll(&mut self) -> Option<ReadOutcome> {
        let receiver = self.pending.as_ref()?;
        match receiver.try_recv() {
            Ok(outcome) => {
                self.pending = None;
                Some(outcome)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                None
            }
        }
    }

    fn busy(&self) -> bool {
        self.pending.is_some()
    }
}

#[cfg(test)]
pub(crate) use fake::{HeldHandle, HeldReader};

#[cfg(test)]
mod fake {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Debug, Default)]
    struct HeldState {
        requests: Vec<ReadRequest>,
        immediate: Option<Result<ReadAnswer, String>>,
        ready: Option<ReadOutcome>,
        busy: bool,
    }

    /// A reader that holds its answer until the test releases it. No thread, no sleep, no clock.
    #[derive(Debug)]
    pub(crate) struct HeldReader {
        state: Rc<RefCell<HeldState>>,
    }

    /// The test's side of a [`HeldReader`].
    #[derive(Debug, Clone)]
    pub(crate) struct HeldHandle {
        state: Rc<RefCell<HeldState>>,
    }

    impl HeldReader {
        pub(crate) fn new() -> (Self, HeldHandle) {
            let state = Rc::new(RefCell::new(HeldState::default()));
            (
                Self {
                    state: Rc::clone(&state),
                },
                HeldHandle { state },
            )
        }
    }

    impl HeldHandle {
        /// Every request started so far, in order.
        pub(crate) fn requests(&self) -> Vec<ReadRequest> {
            self.state.borrow().requests.clone()
        }

        /// Makes the outcome of the latest request available to the next `poll`.
        pub(crate) fn answer(&self, result: Result<ReadAnswer, String>) {
            let mut state = self.state.borrow_mut();
            if let Some(request) = state.requests.last() {
                let id = request.id;
                state.ready = Some(ReadOutcome { id, result });
            }
        }

        /// Answers every later `start` at once.
        pub(crate) fn set_immediate(&self, result: Result<ReadAnswer, String>) {
            self.state.borrow_mut().immediate = Some(result);
        }
    }

    impl DirReader for HeldReader {
        fn start(&mut self, request: ReadRequest) {
            let mut state = self.state.borrow_mut();
            let id = request.id;
            state.requests.push(request);
            state.busy = true;
            state.ready = state
                .immediate
                .clone()
                .map(|result| ReadOutcome { id, result });
        }

        fn poll(&mut self) -> Option<ReadOutcome> {
            let mut state = self.state.borrow_mut();
            let outcome = state.ready.take()?;
            state.busy = false;
            Some(outcome)
        }

        fn busy(&self) -> bool {
            self.state.borrow().busy
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::probe::{RawEntry, StdDirProbe};
    use std::ffi::OsString;
    use std::fs;

    const CEILING: Duration = Duration::from_secs(10);

    fn answer(names: &[&str]) -> ReadAnswer {
        ReadAnswer {
            canonical: Some(PathBuf::from("/canonical")),
            listing: DirListing {
                entries: names
                    .iter()
                    .map(|name| RawEntry {
                        name: OsString::from(name),
                        is_dir: true,
                    })
                    .collect(),
                more: false,
            },
        }
    }

    fn request(id: u64, dir: &str) -> ReadRequest {
        ReadRequest {
            id,
            dir: PathBuf::from(dir),
            limit: READ_LIMIT,
        }
    }

    #[test]
    fn the_thread_reader_lists_a_real_directory_and_stays_busy_until_polled() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        fs::create_dir(root.join("d")).unwrap();
        let mut reader = ThreadDirReader::new(Arc::new(StdDirProbe));
        assert!(!reader.busy());
        assert_eq!(reader.poll(), None);

        reader.start(ReadRequest {
            id: 7,
            dir: root.clone(),
            limit: READ_LIMIT,
        });
        assert!(reader.busy());
        let outcome = reader.wait_outcome(CEILING).expect("the read answered");
        assert_eq!(outcome.id, 7);
        let read = outcome.result.unwrap();
        assert_eq!(read.canonical, Some(root));
        assert_eq!(read.listing.entries.len(), 1);
        assert!(read.listing.entries[0].is_dir);
        assert!(!reader.busy());
    }

    #[test]
    fn the_thread_reader_poll_returns_the_outcome_once() {
        let tmp = tempfile::tempdir().unwrap();
        let mut reader = ThreadDirReader::new(Arc::new(StdDirProbe));
        reader.start(ReadRequest {
            id: 1,
            dir: tmp.path().to_path_buf(),
            limit: READ_LIMIT,
        });
        let started = std::time::Instant::now();
        let outcome = loop {
            if let Some(outcome) = reader.poll() {
                break outcome;
            }
            assert!(started.elapsed() < CEILING, "the read never answered");
            thread::yield_now();
        };
        assert_eq!(outcome.id, 1);
        assert!(!reader.busy());
        assert_eq!(reader.poll(), None);
    }

    #[test]
    fn the_thread_reader_reports_the_os_text_of_a_failed_read() {
        let tmp = tempfile::tempdir().unwrap();
        let mut reader = ThreadDirReader::new(Arc::new(StdDirProbe));
        reader.start(ReadRequest {
            id: 2,
            dir: tmp.path().join("gone"),
            limit: READ_LIMIT,
        });
        let outcome = reader.wait_outcome(CEILING).expect("the read answered");
        assert_eq!(outcome.id, 2);
        let text = outcome.result.unwrap_err();
        assert!(text.contains("No such file or directory"), "{text}");
    }

    #[test]
    fn a_dropped_reader_does_not_make_the_read_thread_fail() {
        let tmp = tempfile::tempdir().unwrap();
        let mut reader = ThreadDirReader::new(Arc::new(StdDirProbe));
        reader.start(ReadRequest {
            id: 3,
            dir: tmp.path().to_path_buf(),
            limit: READ_LIMIT,
        });
        drop(reader);
    }

    #[test]
    fn the_held_reader_holds_until_the_test_answers() {
        let (mut reader, handle) = HeldReader::new();
        assert!(!reader.busy());
        reader.start(request(1, "/a"));
        assert!(reader.busy());
        assert_eq!(reader.poll(), None);
        assert!(reader.busy());
        assert_eq!(handle.requests(), [request(1, "/a")]);

        handle.answer(Ok(answer(&["x"])));
        assert_eq!(
            reader.poll(),
            Some(ReadOutcome {
                id: 1,
                result: Ok(answer(&["x"])),
            })
        );
        assert!(!reader.busy());
        assert_eq!(reader.poll(), None);
    }

    #[test]
    fn the_held_reader_answers_the_latest_request() {
        let (mut reader, handle) = HeldReader::new();
        reader.start(request(1, "/a"));
        reader.poll();
        reader.start(request(2, "/b"));
        handle.answer(Err("Permission denied (os error 13)".to_string()));
        let outcome = reader.poll().unwrap();
        assert_eq!(outcome.id, 2);
        assert_eq!(
            outcome.result.unwrap_err(),
            "Permission denied (os error 13)"
        );
        assert_eq!(handle.requests().len(), 2);
    }

    #[test]
    fn the_held_reader_in_immediate_mode_answers_at_once() {
        let (mut reader, handle) = HeldReader::new();
        handle.set_immediate(Ok(answer(&["code"])));
        reader.start(request(4, "/home"));
        assert!(reader.busy());
        let outcome = reader.poll().unwrap();
        assert_eq!(outcome.id, 4);
        assert_eq!(outcome.result, Ok(answer(&["code"])));
        assert!(!reader.busy());

        reader.start(request(5, "/home/dev"));
        assert_eq!(reader.poll().unwrap().id, 5);
    }
}
