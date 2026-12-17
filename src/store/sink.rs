//! Writing the saved state, and where the write became durable (research P-11).

use std::fmt;
use std::fmt::Debug;
use std::io;

use super::{SavedState, StateLocation, WriteStep, write_atomic};

/// A save that failed. `committed` tells whether the new file was already in place.
#[derive(Debug)]
pub struct SaveError {
    /// The rename happened before the failure: the file on disk is the new state, so the caller
    /// must apply the change in memory too and warn that it is unconfirmed.
    pub committed: bool,
    pub source: io::Error,
}

/// Where the project list is written. The App replaces its list only after a save committed.
pub trait StateSink: Debug {
    fn save(&mut self, state: &SavedState) -> Result<(), SaveError>;
}

/// Called after each [`WriteStep`]; an error stops the write there, as a crash would.
type Hook = Box<dyn FnMut(WriteStep) -> io::Result<()>>;

/// The production sink: the whole state through [`write_atomic`] into `state.json`.
pub struct FileSink {
    location: StateLocation,
    hook: Option<Hook>,
}

impl FileSink {
    pub fn new(location: StateLocation) -> Self {
        Self {
            location,
            hook: None,
        }
    }

    /// A sink whose writes call `hook` after every step, to reproduce an interruption in tests.
    pub fn with_hook(
        location: StateLocation,
        hook: impl FnMut(WriteStep) -> io::Result<()> + 'static,
    ) -> Self {
        Self {
            location,
            hook: Some(Box::new(hook)),
        }
    }
}

impl Debug for FileSink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileSink")
            .field("location", &self.location)
            .field("hook", &self.hook.as_ref().map(|_| "<hook>"))
            .finish()
    }
}

impl StateSink for FileSink {
    fn save(&mut self, state: &SavedState) -> Result<(), SaveError> {
        let mut bytes = serde_json::to_vec_pretty(state).map_err(|err| SaveError {
            committed: false,
            source: io::Error::other(err),
        })?;
        bytes.push(b'\n');

        let mut renamed = false;
        let hook = &mut self.hook;
        let result = write_atomic(&self.location.dir, "state.json", &bytes, &mut |step| {
            // The hook sees the step first, so a hook error after `Renamed` still counts it.
            if step == WriteStep::Renamed {
                renamed = true;
            }
            match hook {
                Some(hook) => hook(step),
                None => Ok(()),
            }
        });
        result.map_err(|source| SaveError {
            committed: renamed,
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::ProjectList;
    use crate::sessions::SessionList;
    use crate::settings::Settings;
    use crate::store::{LoadOutcome, load};
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    const STEPS: [WriteStep; 5] = [
        WriteStep::TempCreated,
        WriteStep::TempWritten,
        WriteStep::TempFlushed,
        WriteStep::Renamed,
        WriteStep::DirFlushed,
    ];

    fn old_state() -> SavedState {
        SavedState::default()
    }

    fn new_state() -> SavedState {
        let list = ProjectList::default()
            .with_added("/tmp/x/api", true)
            .unwrap();
        SavedState::from((&list, &SessionList::default(), &Settings::default()))
    }

    fn pretty(state: &SavedState) -> Vec<u8> {
        let mut bytes = serde_json::to_vec_pretty(state).unwrap();
        bytes.push(b'\n');
        bytes
    }

    /// A location in a fresh temp dir whose `state.json` holds `old_state()`.
    fn seeded() -> (tempfile::TempDir, StateLocation) {
        let tmp = tempfile::tempdir().unwrap();
        let location = StateLocation::new(tmp.path().join(".oxherd"));
        fs::create_dir_all(&location.dir).unwrap();
        fs::write(&location.state_file, pretty(&old_state())).unwrap();
        (tmp, location)
    }

    #[test]
    fn a_save_writes_the_pretty_json_with_a_trailing_newline_and_mode_0600() {
        let (_tmp, location) = seeded();
        let mut sink = FileSink::new(location.clone());

        sink.save(&new_state()).unwrap();

        assert_eq!(
            fs::read(&location.state_file).unwrap(),
            pretty(&new_state())
        );
        let mode = fs::metadata(&location.state_file)
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(!location.temp_file.exists());
    }

    #[test]
    fn committed_is_false_for_a_failure_up_to_the_rename() {
        for stop_after in [
            WriteStep::TempCreated,
            WriteStep::TempWritten,
            WriteStep::TempFlushed,
        ] {
            let (_tmp, location) = seeded();
            let mut sink = FileSink::with_hook(location.clone(), move |step| {
                if step == stop_after {
                    Err(io::Error::other("stopped"))
                } else {
                    Ok(())
                }
            });

            let err = sink.save(&new_state()).unwrap_err();

            assert!(!err.committed, "{stop_after:?}");
            assert_eq!(err.source.to_string(), "stopped");
            // The old file is intact and valid.
            assert_eq!(
                fs::read(&location.state_file).unwrap(),
                pretty(&old_state())
            );
            assert!(matches!(
                load(&location.state_file, &location.worktrees),
                LoadOutcome::Valid(_)
            ));
        }
    }

    #[test]
    fn committed_is_false_when_the_rename_itself_fails() {
        let (_tmp, location) = seeded();
        // A directory at the target: `rename` of a file over it fails.
        fs::remove_file(&location.state_file).unwrap();
        fs::create_dir(&location.state_file).unwrap();
        let mut sink = FileSink::new(location.clone());

        let err = sink.save(&new_state()).unwrap_err();

        assert!(!err.committed);
        assert!(location.state_file.is_dir());
    }

    #[test]
    fn committed_is_true_for_a_failure_after_the_rename() {
        for stop_after in [WriteStep::Renamed, WriteStep::DirFlushed] {
            let (_tmp, location) = seeded();
            let mut sink = FileSink::with_hook(location.clone(), move |step| {
                if step == stop_after {
                    Err(io::Error::other("stopped"))
                } else {
                    Ok(())
                }
            });

            let err = sink.save(&new_state()).unwrap_err();

            assert!(err.committed, "{stop_after:?}");
            assert_eq!(
                fs::read(&location.state_file).unwrap(),
                pretty(&new_state())
            );
            assert!(matches!(
                load(&location.state_file, &location.worktrees),
                LoadOutcome::Valid(_)
            ));
        }
    }

    #[test]
    fn the_hook_sees_every_step_in_order() {
        let (_tmp, location) = seeded();
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let recorder = std::rc::Rc::clone(&seen);
        let mut sink = FileSink::with_hook(location, move |step| {
            recorder.borrow_mut().push(step);
            Ok(())
        });

        sink.save(&new_state()).unwrap();

        assert_eq!(*seen.borrow(), STEPS);
    }

    #[test]
    fn a_sink_without_a_hook_prints_as_such_and_a_hooked_one_hides_the_closure() {
        let (_tmp, location) = seeded();
        let plain = format!("{:?}", FileSink::new(location.clone()));
        assert!(plain.contains("hook: None"), "{plain}");
        let hooked = format!("{:?}", FileSink::with_hook(location, |_| Ok(())));
        assert!(hooked.contains("<hook>"), "{hooked}");
    }
}
