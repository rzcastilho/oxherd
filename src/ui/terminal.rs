//! Terminal lifecycle guard.

use std::io::{self, Write};
use std::panic;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ratatui::crossterm::cursor::{Hide, Show};
use ratatui::crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};

/// The eight terminal operations the lifecycle needs, behind a trait so tests can record them.
pub trait TerminalControl: Send + Sync {
    fn enable_raw_mode(&self) -> io::Result<()>;
    fn enter_alternate_screen(&self) -> io::Result<()>;
    fn hide_cursor(&self) -> io::Result<()>;
    fn leave_alternate_screen(&self) -> io::Result<()>;
    fn disable_raw_mode(&self) -> io::Result<()>;
    fn show_cursor(&self) -> io::Result<()>;
    fn enable_bracketed_paste(&self) -> io::Result<()>;
    fn disable_bracketed_paste(&self) -> io::Result<()>;
}

/// `TerminalControl` over crossterm, writing to standard output.
#[derive(Debug, Clone, Copy, Default)]
pub struct CrosstermControl;

impl TerminalControl for CrosstermControl {
    fn enable_raw_mode(&self) -> io::Result<()> {
        enable_raw_mode()
    }

    fn enter_alternate_screen(&self) -> io::Result<()> {
        execute!(io::stdout(), EnterAlternateScreen)
    }

    fn hide_cursor(&self) -> io::Result<()> {
        execute!(io::stdout(), Hide)
    }

    fn leave_alternate_screen(&self) -> io::Result<()> {
        execute!(io::stdout(), LeaveAlternateScreen)
    }

    fn disable_raw_mode(&self) -> io::Result<()> {
        disable_raw_mode()
    }

    fn show_cursor(&self) -> io::Result<()> {
        execute!(io::stdout(), Show)
    }

    fn enable_bracketed_paste(&self) -> io::Result<()> {
        execute!(io::stdout(), EnableBracketedPaste)
    }

    fn disable_bracketed_paste(&self) -> io::Result<()> {
        execute!(io::stdout(), DisableBracketedPaste)
    }
}

/// Puts the terminal into the main-screen mode and puts it back on drop or panic.
///
/// Open order: install panic hook, raw mode, alternate screen, hide cursor, bracketed paste on.
/// Restore order: bracketed paste off, leave alternate screen, raw mode off, show cursor. Restore
/// runs at most once.
pub struct TerminalSession {
    control: Arc<dyn TerminalControl>,
    active: Arc<AtomicBool>,
}

impl TerminalSession {
    /// Opens the session. When a step fails, the steps already done are undone and the error returned.
    pub fn open(control: Arc<dyn TerminalControl>) -> io::Result<Self> {
        let active = Arc::new(AtomicBool::new(false));

        let previous = panic::take_hook();
        {
            let control = Arc::clone(&control);
            let active = Arc::clone(&active);
            panic::set_hook(Box::new(move |info| {
                restore(control.as_ref(), &active);
                previous(info);
            }));
        }

        let session = Self { control, active };
        session.active.store(true, Ordering::SeqCst);
        // A failure drops `session`, which restores whatever was already changed.
        session.control.enable_raw_mode()?;
        session.control.enter_alternate_screen()?;
        session.control.hide_cursor()?;
        session.control.enable_bracketed_paste()?;
        Ok(session)
    }

    /// Restores the terminal now, ignoring errors. Dropping the session does the same.
    pub fn restore(&self) {
        restore(self.control.as_ref(), &self.active);
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        self.restore();
    }
}

/// Runs the four inverse operations once; later calls do nothing. Every step is tried even
/// when an earlier one fails, since there is nobody left to tell.
fn restore(control: &dyn TerminalControl, active: &AtomicBool) {
    if !active.swap(false, Ordering::SeqCst) {
        return;
    }
    let _ = control.disable_bracketed_paste();
    let _ = control.leave_alternate_screen();
    let _ = control.disable_raw_mode();
    let _ = control.show_cursor();
    let _ = io::stdout().flush();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Serializes the tests that replace the process-wide panic hook.
    static HOOK_LOCK: Mutex<()> = Mutex::new(());

    #[derive(Default)]
    struct Recorder {
        calls: Mutex<Vec<&'static str>>,
        fail_on: Option<&'static str>,
    }

    impl Recorder {
        fn failing_on(step: &'static str) -> Self {
            Self {
                calls: Mutex::default(),
                fail_on: Some(step),
            }
        }

        fn record(&self, step: &'static str) -> io::Result<()> {
            self.calls.lock().unwrap().push(step);
            match self.fail_on {
                Some(failing) if failing == step => Err(io::Error::other(step)),
                _ => Ok(()),
            }
        }

        fn calls(&self) -> Vec<&'static str> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl TerminalControl for Recorder {
        fn enable_raw_mode(&self) -> io::Result<()> {
            self.record("raw on")
        }
        fn enter_alternate_screen(&self) -> io::Result<()> {
            self.record("alt on")
        }
        fn hide_cursor(&self) -> io::Result<()> {
            self.record("cursor hide")
        }
        fn leave_alternate_screen(&self) -> io::Result<()> {
            self.record("alt off")
        }
        fn disable_raw_mode(&self) -> io::Result<()> {
            self.record("raw off")
        }
        fn show_cursor(&self) -> io::Result<()> {
            self.record("cursor show")
        }
        fn enable_bracketed_paste(&self) -> io::Result<()> {
            self.record("paste on")
        }
        fn disable_bracketed_paste(&self) -> io::Result<()> {
            self.record("paste off")
        }
    }

    const OPEN: [&str; 4] = ["raw on", "alt on", "cursor hide", "paste on"];
    const RESTORE: [&str; 4] = ["paste off", "alt off", "raw off", "cursor show"];

    /// Runs `body` while holding the hook lock and puts the previous panic hook back afterwards.
    fn with_hook_guard<T>(body: impl FnOnce() -> T) -> T {
        let _lock = HOOK_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let original = panic::take_hook();
        let result = body();
        panic::set_hook(original);
        result
    }

    #[test]
    fn open_runs_raw_mode_alternate_screen_hide_cursor_then_bracketed_paste() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            assert_eq!(recorder.calls(), OPEN);
            std::mem::forget(session);
        });
    }

    #[test]
    fn drop_restores_in_reverse_visual_order() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            drop(TerminalSession::open(recorder.clone()).unwrap());
            assert_eq!(recorder.calls(), [OPEN, RESTORE].concat());
        });
    }

    #[test]
    fn restoring_twice_restores_once() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            session.restore();
            session.restore();
            drop(session);
            assert_eq!(recorder.calls(), [OPEN, RESTORE].concat());
        });
    }

    #[test]
    fn a_panic_restores_before_the_previous_hook_runs() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let previous_ran_after_restore = Arc::new(AtomicBool::new(false));
            {
                let recorder = Arc::clone(&recorder);
                let flag = Arc::clone(&previous_ran_after_restore);
                panic::set_hook(Box::new(move |_| {
                    flag.store(recorder.calls().ends_with(&RESTORE), Ordering::SeqCst);
                }));
            }

            let session = TerminalSession::open(recorder.clone()).unwrap();
            let caught = panic::catch_unwind(|| panic!("boom"));
            assert!(caught.is_err());
            assert!(previous_ran_after_restore.load(Ordering::SeqCst));

            // Dropping after the hook already restored does not restore again.
            drop(session);
            assert_eq!(recorder.calls(), [OPEN, RESTORE].concat());
        });
    }

    #[test]
    fn a_failed_open_step_undoes_the_steps_already_done() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::failing_on("alt on"));
            let error = TerminalSession::open(recorder.clone()).err().unwrap();
            assert_eq!(error.to_string(), "alt on");
            assert_eq!(
                recorder.calls(),
                [
                    "raw on",
                    "alt on",
                    "paste off",
                    "alt off",
                    "raw off",
                    "cursor show"
                ]
            );
        });
    }

    #[test]
    fn a_failed_bracketed_paste_step_still_restores_what_was_entered() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::failing_on("paste on"));
            let error = TerminalSession::open(recorder.clone()).err().unwrap();
            assert_eq!(error.to_string(), "paste on");
            assert_eq!(recorder.calls(), [OPEN, RESTORE].concat());
        });
    }
}
