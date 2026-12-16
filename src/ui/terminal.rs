//! Terminal lifecycle guard.

use std::fmt::Debug;
use std::io::{self, Write};
use std::panic;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ratatui::crossterm::cursor::{Hide, Show};
use ratatui::crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};

/// The ten terminal operations the lifecycle needs, behind a trait so tests can record them.
pub trait TerminalControl: Send + Sync {
    fn enable_raw_mode(&self) -> io::Result<()>;
    fn enter_alternate_screen(&self) -> io::Result<()>;
    fn hide_cursor(&self) -> io::Result<()>;
    fn leave_alternate_screen(&self) -> io::Result<()>;
    fn disable_raw_mode(&self) -> io::Result<()>;
    fn show_cursor(&self) -> io::Result<()>;
    fn enable_bracketed_paste(&self) -> io::Result<()>;
    fn disable_bracketed_paste(&self) -> io::Result<()>;
    fn enable_mouse_reports(&self) -> io::Result<()>;
    fn disable_mouse_reports(&self) -> io::Result<()>;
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

    fn enable_mouse_reports(&self) -> io::Result<()> {
        write_mouse_reports(&mut io::stdout(), true)
    }

    fn disable_mouse_reports(&self) -> io::Result<()> {
        write_mouse_reports(&mut io::stdout(), false)
    }
}

/// Writes the two private modes of contracts/terminal-mouse.md §1 and flushes: normal tracking
/// (`?1000`, presses and the wheel, no pointer motion) and SGR coordinates (`?1006`). No other
/// mouse mode is ever written.
fn write_mouse_reports(out: &mut impl Write, on: bool) -> io::Result<()> {
    let bytes: &[u8] = if on {
        b"\x1b[?1000h\x1b[?1006h"
    } else {
        b"\x1b[?1006l\x1b[?1000l"
    };
    out.write_all(bytes)?;
    out.flush()
}

/// The one place the attention bell reaches the terminal (contracts/bell.md "Output").
pub trait BellOutput: Debug {
    /// Rings once. A failed write is not retried and raises nothing (FR-017).
    fn ring(&self);
}

/// `BellOutput` that writes a single BEL byte to standard output.
#[derive(Debug, Clone, Copy, Default)]
pub struct TerminalBell;

impl BellOutput for TerminalBell {
    fn ring(&self) {
        ring_on(&mut io::stdout());
    }
}

/// Writes exactly `0x07` and flushes; both results are ignored.
fn ring_on(out: &mut impl Write) {
    let _ = out.write_all(&[0x07]);
    let _ = out.flush();
}

/// A bell that only counts. Clones share one count, so a test keeps a clone and reads
/// [`RecordingBell::rings`]. It writes nothing anywhere, so it also stands for a terminal that
/// discards the bell.
#[derive(Debug, Clone, Default)]
pub struct RecordingBell {
    rings: Arc<AtomicUsize>,
}

impl RecordingBell {
    /// How many times any clone has rung.
    pub fn rings(&self) -> usize {
        self.rings.load(Ordering::SeqCst)
    }
}

impl BellOutput for RecordingBell {
    fn ring(&self) {
        self.rings.fetch_add(1, Ordering::SeqCst);
    }
}

/// Puts the terminal into the main-screen mode and puts it back on drop or panic.
///
/// Open order: install panic hook, raw mode, alternate screen, hide cursor, bracketed paste on.
/// Restore order: mouse reports off (when on), bracketed paste off, leave alternate screen, raw
/// mode off, show cursor. Restore runs at most once.
///
/// [`TerminalSession::suspend`] gives the screen to another program for a while and
/// [`TerminalSession::resume`] takes it back (research S-13). A restore while suspended skips the
/// steps `suspend` already did.
///
/// Mouse reports are not part of `open`: the run loop asks for them with
/// [`TerminalSession::set_mouse_reports`] and `suspend` and `restore` release them first.
pub struct TerminalSession {
    control: Arc<dyn TerminalControl>,
    active: Arc<AtomicBool>,
    /// Bracketed paste is off, the alternate screen is left and the cursor is shown, and nothing
    /// has put them back.
    suspended: Arc<AtomicBool>,
    /// The terminal was last asked for mouse reports and not yet told to stop
    /// (data-model.md `TerminalSession.mouse`). Starts off.
    mouse: Arc<AtomicBool>,
}

/// What the run loop needs to hand the whole terminal to an attached agent and get it back.
pub trait Screen {
    /// Leaves the main screen so another program can use the terminal.
    fn suspend(&self) -> io::Result<()>;
    /// Takes the main screen back after [`Screen::suspend`].
    fn resume(&self) -> io::Result<()>;
    /// Asks the terminal for mouse reports, or stops asking. Writes only on a change; never fails.
    fn set_mouse_reports(&self, on: bool);
}

/// A screen with no terminal behind it, for loops that have none (tests, scripted drivers).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoScreen;

impl Screen for NoScreen {
    fn suspend(&self) -> io::Result<()> {
        Ok(())
    }

    fn resume(&self) -> io::Result<()> {
        Ok(())
    }

    fn set_mouse_reports(&self, _on: bool) {}
}

impl TerminalSession {
    /// Opens the session. When a step fails, the steps already done are undone and the error returned.
    pub fn open(control: Arc<dyn TerminalControl>) -> io::Result<Self> {
        let active = Arc::new(AtomicBool::new(false));
        let suspended = Arc::new(AtomicBool::new(false));
        let mouse = Arc::new(AtomicBool::new(false));

        let previous = panic::take_hook();
        {
            let control = Arc::clone(&control);
            let active = Arc::clone(&active);
            let suspended = Arc::clone(&suspended);
            let mouse = Arc::clone(&mouse);
            panic::set_hook(Box::new(move |info| {
                restore(control.as_ref(), &active, &suspended, &mouse);
                previous(info);
            }));
        }

        let session = Self {
            control,
            active,
            suspended,
            mouse,
        };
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
        restore(
            self.control.as_ref(),
            &self.active,
            &self.suspended,
            &self.mouse,
        );
    }

    /// Asks the terminal for mouse reports, or stops asking. Writes only when the request differs
    /// from the last one, and does nothing while suspended or restored. A failed write is ignored
    /// and the flag still takes the requested value, so a refused request is not retried at every
    /// draw (FR-012).
    pub fn set_mouse_reports(&self, on: bool) {
        if !self.active.load(Ordering::SeqCst) || self.suspended.load(Ordering::SeqCst) {
            return;
        }
        if self.mouse.swap(on, Ordering::SeqCst) == on {
            return;
        }
        let _ = if on {
            self.control.enable_mouse_reports()
        } else {
            self.control.disable_mouse_reports()
        };
    }

    /// Mouse reports off (when on), bracketed paste off, leave the alternate screen, show the
    /// cursor. Raw mode stays on, so no
    /// moment exists in which `Ctrl+C` would raise `SIGINT` in the manager. Does nothing when
    /// already suspended or restored. When a step fails, the error comes back and a later restore
    /// runs every step.
    pub fn suspend(&self) -> io::Result<()> {
        if !self.active.load(Ordering::SeqCst) || self.suspended.load(Ordering::SeqCst) {
            return Ok(());
        }
        if self.mouse.swap(false, Ordering::SeqCst) {
            let _ = self.control.disable_mouse_reports();
        }
        self.control.disable_bracketed_paste()?;
        self.control.leave_alternate_screen()?;
        self.control.show_cursor()?;
        self.suspended.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// Enter the alternate screen, hide the cursor, bracketed paste on. Mouse reports stay off: the
    /// run loop asks again at the next draw when they are wanted. Does nothing unless suspended. When a step fails, the error comes back and a later restore runs every step.
    pub fn resume(&self) -> io::Result<()> {
        if !self.suspended.swap(false, Ordering::SeqCst) {
            return Ok(());
        }
        self.control.enter_alternate_screen()?;
        self.control.hide_cursor()?;
        self.control.enable_bracketed_paste()?;
        Ok(())
    }
}

impl Screen for TerminalSession {
    fn suspend(&self) -> io::Result<()> {
        Self::suspend(self)
    }

    fn resume(&self) -> io::Result<()> {
        Self::resume(self)
    }

    fn set_mouse_reports(&self, on: bool) {
        Self::set_mouse_reports(self, on);
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        self.restore();
    }
}

/// Runs the inverse operations once; later calls do nothing. Mouse reports are released first when
/// on. While suspended, the steps `suspend` already did are skipped. Every step is tried even when
/// an earlier one fails, since there is nobody left to tell.
fn restore(
    control: &dyn TerminalControl,
    active: &AtomicBool,
    suspended: &AtomicBool,
    mouse: &AtomicBool,
) {
    if !active.swap(false, Ordering::SeqCst) {
        return;
    }
    if mouse.swap(false, Ordering::SeqCst) {
        let _ = control.disable_mouse_reports();
    }
    let undone = suspended.swap(false, Ordering::SeqCst);
    if !undone {
        let _ = control.disable_bracketed_paste();
        let _ = control.leave_alternate_screen();
    }
    let _ = control.disable_raw_mode();
    if !undone {
        let _ = control.show_cursor();
    }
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
        fail_on: Mutex<Option<&'static str>>,
    }

    impl Recorder {
        fn failing_on(step: &'static str) -> Self {
            let recorder = Self::default();
            recorder.fail_from_now_on(step);
            recorder
        }

        /// Makes `step` fail from the next time it runs, whatever happened before.
        fn fail_from_now_on(&self, step: &'static str) {
            *self.fail_on.lock().unwrap() = Some(step);
        }

        fn record(&self, step: &'static str) -> io::Result<()> {
            self.calls.lock().unwrap().push(step);
            match *self.fail_on.lock().unwrap() {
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
        fn enable_mouse_reports(&self) -> io::Result<()> {
            self.record("mouse on")
        }
        fn disable_mouse_reports(&self) -> io::Result<()> {
            self.record("mouse off")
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

    const SUSPEND: [&str; 3] = ["paste off", "alt off", "cursor show"];
    const RESUME: [&str; 3] = ["alt on", "cursor hide", "paste on"];

    #[test]
    fn suspend_turns_paste_off_leaves_the_alternate_screen_and_shows_the_cursor_keeping_raw_mode() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            session.suspend().unwrap();
            assert_eq!(recorder.calls(), [OPEN.as_slice(), &SUSPEND].concat());
            assert!(!recorder.calls().contains(&"raw off"));
            std::mem::forget(session);
        });
    }

    #[test]
    fn resume_enters_the_alternate_screen_hides_the_cursor_and_turns_paste_on() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            session.suspend().unwrap();
            session.resume().unwrap();
            assert_eq!(
                recorder.calls(),
                [OPEN.as_slice(), &SUSPEND, &RESUME].concat()
            );
            std::mem::forget(session);
        });
    }

    #[test]
    fn a_restore_after_suspend_skips_the_steps_already_undone() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            session.suspend().unwrap();
            drop(session);
            assert_eq!(
                recorder.calls(),
                [OPEN.as_slice(), &SUSPEND, &["raw off"]].concat()
            );
        });
    }

    #[test]
    fn a_restore_after_resume_runs_every_step_again() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            session.suspend().unwrap();
            session.resume().unwrap();
            drop(session);
            assert_eq!(
                recorder.calls(),
                [OPEN.as_slice(), &SUSPEND, &RESUME, &RESTORE].concat()
            );
        });
    }

    #[test]
    fn suspend_twice_and_resume_without_suspend_do_nothing() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            session.resume().unwrap();
            assert_eq!(recorder.calls(), OPEN);
            session.suspend().unwrap();
            session.suspend().unwrap();
            assert_eq!(recorder.calls(), [OPEN.as_slice(), &SUSPEND].concat());
            std::mem::forget(session);
        });
    }

    #[test]
    fn a_failed_suspend_step_leaves_a_full_restore_to_do() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::failing_on("alt off"));
            let session = TerminalSession::open(recorder.clone()).unwrap();
            let error = session.suspend().unwrap_err();
            assert_eq!(error.to_string(), "alt off");
            drop(session);
            assert_eq!(
                recorder.calls(),
                [OPEN.as_slice(), &["paste off", "alt off"], &RESTORE].concat()
            );
        });
    }

    #[test]
    fn a_failed_resume_step_leaves_a_full_restore_to_do() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            session.suspend().unwrap();
            recorder.fail_from_now_on("cursor hide");
            let error = session.resume().unwrap_err();
            assert_eq!(error.to_string(), "cursor hide");
            drop(session);
            assert_eq!(
                recorder.calls(),
                [
                    OPEN.as_slice(),
                    &SUSPEND,
                    &["alt on", "cursor hide"],
                    &RESTORE
                ]
                .concat()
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

    /// A writer that fails `write` or `flush` and records what it was given.
    #[derive(Default)]
    struct FailingWriter {
        fail_write: bool,
        fail_flush: bool,
        written: Vec<u8>,
        flushed: bool,
    }

    impl Write for FailingWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.fail_write {
                return Err(io::Error::other("write"));
            }
            self.written.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            self.flushed = true;
            if self.fail_flush {
                return Err(io::Error::other("flush"));
            }
            Ok(())
        }
    }

    #[test]
    fn terminal_bell_writes_nothing_but_bel() {
        let mut out = Vec::new();
        ring_on(&mut out);
        assert_eq!(out, [0x07]);
    }

    #[test]
    fn terminal_bell_flushes_after_the_byte() {
        let mut out = FailingWriter::default();
        ring_on(&mut out);
        assert_eq!(out.written, [0x07]);
        assert!(out.flushed);
    }

    #[test]
    fn terminal_bell_ignores_write_errors() {
        let mut failing_write = FailingWriter {
            fail_write: true,
            ..FailingWriter::default()
        };
        ring_on(&mut failing_write);
        assert!(failing_write.written.is_empty());

        let mut failing_flush = FailingWriter {
            fail_flush: true,
            ..FailingWriter::default()
        };
        ring_on(&mut failing_flush);
        assert_eq!(failing_flush.written, [0x07]);
    }

    #[test]
    fn recording_bell_clones_share_one_count() {
        let bell = RecordingBell::default();
        let boxed: Box<dyn BellOutput> = Box::new(bell.clone());
        assert_eq!(bell.rings(), 0);
        boxed.ring();
        boxed.ring();
        assert_eq!(bell.rings(), 2);
    }

    // ---- mouse reports (contracts/terminal-mouse.md §3) ----

    #[test]
    fn set_mouse_reports_writes_once_per_change() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            assert_eq!(recorder.calls(), OPEN, "open asks for nothing");

            session.set_mouse_reports(false);
            session.set_mouse_reports(true);
            session.set_mouse_reports(true);
            session.set_mouse_reports(false);
            session.set_mouse_reports(false);

            assert_eq!(
                recorder.calls(),
                [OPEN.as_slice(), &["mouse on", "mouse off"]].concat()
            );
            std::mem::forget(session);
        });
    }

    #[test]
    fn set_mouse_reports_does_nothing_while_suspended_or_restored() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            session.suspend().unwrap();

            session.set_mouse_reports(true);

            assert_eq!(recorder.calls(), [OPEN.as_slice(), &SUSPEND].concat());
            // The refused request did not change the state: after resume it still writes.
            session.resume().unwrap();
            session.set_mouse_reports(true);
            assert_eq!(
                recorder.calls(),
                [OPEN.as_slice(), &SUSPEND, &RESUME, &["mouse on"]].concat()
            );

            session.restore();
            let after_restore = recorder.calls().len();
            session.set_mouse_reports(false);
            session.set_mouse_reports(true);
            assert_eq!(recorder.calls().len(), after_restore);
        });
    }

    #[test]
    fn suspend_releases_mouse_first() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            session.set_mouse_reports(true);

            session.suspend().unwrap();

            assert_eq!(
                recorder.calls(),
                [OPEN.as_slice(), &["mouse on", "mouse off"], &SUSPEND].concat()
            );
            std::mem::forget(session);
        });
    }

    #[test]
    fn suspend_with_mouse_off_runs_the_existing_steps_only() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            session.set_mouse_reports(true);
            session.set_mouse_reports(false);

            session.suspend().unwrap();

            assert_eq!(
                recorder.calls(),
                [OPEN.as_slice(), &["mouse on", "mouse off"], &SUSPEND].concat()
            );
            std::mem::forget(session);
        });
    }

    #[test]
    fn resume_does_not_request_mouse() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            session.set_mouse_reports(true);
            session.suspend().unwrap();

            session.resume().unwrap();

            assert_eq!(
                recorder.calls(),
                [
                    OPEN.as_slice(),
                    &["mouse on", "mouse off"],
                    &SUSPEND,
                    &RESUME
                ]
                .concat()
            );
            std::mem::forget(session);
        });
    }

    #[test]
    fn restore_releases_mouse_first() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            session.set_mouse_reports(true);

            drop(session);

            assert_eq!(
                recorder.calls(),
                [OPEN.as_slice(), &["mouse on", "mouse off"], &RESTORE].concat()
            );
        });
    }

    #[test]
    fn restore_with_mouse_off_runs_the_existing_steps_only() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            session.set_mouse_reports(true);
            session.set_mouse_reports(false);

            drop(session);

            assert_eq!(
                recorder.calls(),
                [OPEN.as_slice(), &["mouse on", "mouse off"], &RESTORE].concat()
            );
        });
    }

    #[test]
    fn restore_after_suspend_is_raw_off_only() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let session = TerminalSession::open(recorder.clone()).unwrap();
            session.set_mouse_reports(true);
            session.suspend().unwrap();

            drop(session);

            assert_eq!(
                recorder.calls(),
                [
                    OPEN.as_slice(),
                    &["mouse on", "mouse off"],
                    &SUSPEND,
                    &["raw off"]
                ]
                .concat()
            );
        });
    }

    #[test]
    fn a_panic_releases_mouse_before_the_previous_hook_runs() {
        with_hook_guard(|| {
            let recorder = Arc::new(Recorder::default());
            let released_first = Arc::new(AtomicBool::new(false));
            {
                let recorder = Arc::clone(&recorder);
                let flag = Arc::clone(&released_first);
                panic::set_hook(Box::new(move |_| {
                    let mut tail = vec!["mouse off"];
                    tail.extend(RESTORE);
                    flag.store(recorder.calls().ends_with(&tail), Ordering::SeqCst);
                }));
            }
            let session = TerminalSession::open(recorder.clone()).unwrap();
            session.set_mouse_reports(true);

            let caught = panic::catch_unwind(|| panic!("boom"));

            assert!(caught.is_err());
            assert!(released_first.load(Ordering::SeqCst));
            drop(session);
        });
    }

    #[test]
    fn failing_mouse_steps_are_ignored() {
        with_hook_guard(|| {
            for failing in ["mouse on", "mouse off"] {
                let recorder = Arc::new(Recorder::failing_on(failing));
                let session = TerminalSession::open(recorder.clone()).unwrap();

                // Neither call reports an error, and a refused request is not retried.
                session.set_mouse_reports(true);
                session.set_mouse_reports(true);
                session.suspend().unwrap();
                session.resume().unwrap();
                drop(session);

                // Everything else still restores.
                let calls = recorder.calls();
                assert_eq!(
                    calls.iter().filter(|call| **call == "mouse on").count(),
                    1,
                    "{failing}: {calls:?}"
                );
                assert!(calls.ends_with(&RESTORE), "{failing}: {calls:?}");
                assert!(calls.contains(&"mouse off"), "{failing}: {calls:?}");
            }
        });
    }

    #[test]
    fn mouse_bytes_are_normal_tracking_with_sgr_coordinates_and_nothing_else() {
        let mut on = Vec::new();
        write_mouse_reports(&mut on, true).unwrap();
        assert_eq!(on, b"\x1b[?1000h\x1b[?1006h");

        let mut off = Vec::new();
        write_mouse_reports(&mut off, false).unwrap();
        assert_eq!(off, b"\x1b[?1006l\x1b[?1000l");
    }

    #[test]
    fn mouse_bytes_are_flushed_and_write_errors_come_back() {
        let mut out = FailingWriter::default();
        write_mouse_reports(&mut out, true).unwrap();
        assert!(out.flushed);

        let mut failing = FailingWriter {
            fail_write: true,
            ..FailingWriter::default()
        };
        assert!(write_mouse_reports(&mut failing, true).is_err());
    }
}
