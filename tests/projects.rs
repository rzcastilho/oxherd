#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Registering projects through the main screen, in-process: `run_launch` on a temp environment,
//! key and paste events fed to the `App`, a real `FileSink`, real temp directories and git
//! repositories. A restart is a second `run_launch` on the same environment.

mod common;

use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use oxherd::launch::Launched;
use oxherd::projects::ProjectId;
use oxherd::store::{self, FileSink, LoadOutcome, SavedState, StateLocation, WriteStep};
use oxherd::ui::{Mode, Notice, NoticeKind, save_failed_lines};
use ratatui::crossterm::event::{Event, KeyCode, KeyModifiers, MouseEvent, MouseEventKind};

use common::{
    TempEnv, canonical, git_init, git_worktree_add, key, launch_in_process, paste, press,
    read_state, render_lines, restart, screen, seed_sessions, seed_state, selected_index,
    snapshot_dir, state_json, state_json_v2, state_json_written, type_text, working_sessions,
};

/// The Browse summary on a 110-column screen: the full line is 126 cells wide.
const SUMMARY_BROWSE_110: &str = "? Help  a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  i Diagnostics  s";
/// The Browse summary on a 120-column screen.
const SUMMARY_BROWSE_120: &str = "? Help  a Add project  n New session  p Quick prompt  ↑↓ Select  f Fold  r Rename  X Remove  i Diagnostics  s Settings";
const SUMMARY_INPUT: &str = "Enter Confirm  Esc Cancel";
const SUMMARY_ADD_INPUT: &str = "Enter Confirm  Tab Complete  Esc Cancel";
const SUMMARY_EMPTY: &str = "? Help  a Add project  i Diagnostics  s Settings  q Quit";
const SUMMARY_CONFIRM: &str = "y Remove  any other key Cancel";
const NO_SESSIONS: &str = "Starting 0  Working 0  Waiting 0  Idle 0  Exited 0";

/// A temp environment with `home/code/` and a launched main screen whose relative paths resolve
/// against `home/`.
struct Rig {
    env: TempEnv,
    launched: Launched,
}

impl Rig {
    fn new() -> Self {
        let env = TempEnv::new();
        fs::create_dir_all(env.home().join("code")).unwrap();
        let launched = launch_in_process(&env, &env.home());
        Self { env, launched }
    }

    /// `home/<relative>` as a directory (parents included).
    fn dir(&self, relative: &str) -> PathBuf {
        let path = self.env.home().join(relative);
        fs::create_dir_all(&path).unwrap();
        path
    }

    /// The canonical path of `home/<relative>` as the project list stores it.
    fn stored(&self, relative: &str) -> String {
        canonical(&self.env.home().join(relative))
            .to_str()
            .unwrap()
            .to_string()
    }

    fn send(&mut self, event: Event) {
        self.launched
            .app
            .handle_event(&event, &mut self.launched.services);
    }

    fn type_text(&mut self, text: &str) {
        type_text(&mut self.launched.app, &mut self.launched.services, text);
    }

    fn paste(&mut self, text: &str) {
        paste(&mut self.launched.app, &mut self.launched.services, text);
    }

    fn enter(&mut self) {
        self.send(press(KeyCode::Enter, KeyModifiers::NONE));
    }

    /// `a`, the text, `Enter`.
    fn add(&mut self, text: &str) {
        self.send(key('a'));
        self.type_text(text);
        self.enter();
    }

    /// A rig launched over a seeded version-3 state: `(name, repository, folded)` per project, ids
    /// from 1, paths `/srv/p/<name>` (never on disk, so the launch re-check keeps the flags and
    /// marks every header [`MISSING`]).
    fn seeded(projects: &[(&str, bool, bool)]) -> Self {
        Self::seeded_with_sessions(projects, &[])
    }

    /// As [`Rig::seeded`], with the session records `(id, project id, name)`, all Exited: the
    /// launch then asks the host nothing, and the records still count for the remove gate.
    fn seeded_with_sessions(
        projects: &[(&str, bool, bool)],
        sessions: &[(u64, u64, &str)],
    ) -> Self {
        let env = TempEnv::new();
        fs::create_dir_all(env.home().join("code")).unwrap();
        let paths: Vec<String> = projects
            .iter()
            .map(|(name, _, _)| format!("/srv/p/{name}"))
            .collect();
        let rows: Vec<(u64, &str, &str, bool, bool)> = projects
            .iter()
            .zip(&paths)
            .zip(1u64..)
            .map(|(((name, repository, folded), path), id)| {
                (id, *name, path.as_str(), *repository, *folded)
            })
            .collect();
        let sessions: Vec<(u64, u64, &str, &str)> = sessions
            .iter()
            .map(|&(id, project, name)| (id, project, name, "exited"))
            .collect();
        seed_sessions(&env, &rows, &sessions);
        let launched = launch_in_process(&env, &env.home());
        Self { env, launched }
    }

    fn screen(&mut self, width: u16, height: u16) -> Vec<String> {
        render_lines(
            &mut self.launched.app,
            &self.launched.services,
            width,
            height,
        )
    }

    fn state(&self) -> Vec<u8> {
        read_state(&self.env)
    }

    fn names(&self) -> Vec<&str> {
        self.launched
            .app
            .projects
            .projects
            .iter()
            .map(|project| project.name.as_str())
            .collect()
    }

    /// The text of the open input; panics when none is open.
    fn input_text(&self) -> &str {
        match &self.launched.app.mode {
            Mode::Input(prompt) => &prompt.input.text,
            other => panic!("expected an open input, found {other:?}"),
        }
    }

    /// The inline error lines of the open input; panics when none is open.
    fn input_errors(&self) -> &[String] {
        match &self.launched.app.mode {
            Mode::Input(prompt) => &prompt.errors,
            other => panic!("expected an open input, found {other:?}"),
        }
    }

    fn assert_browsing(&self) {
        assert_eq!(self.launched.app.mode, Mode::Browse);
    }

    /// The input is open with `text`, shows exactly `errors`, and nothing was added or written.
    fn assert_refused(&self, text: &str, errors: &[String], state_before: &[u8]) {
        assert_eq!(self.input_text(), text);
        assert_eq!(self.input_errors(), errors);
        assert!(self.launched.app.projects.projects.is_empty());
        assert_eq!(self.state(), state_before);
    }
}

/// A header row as contracts/main-screen.md writes it.
fn header(marker: &str, name: &str, tail: &str) -> String {
    format!("{marker}▾ {name}  {NO_SESSIONS}{tail}  no sessions · n New session")
}

fn unresolvable(attempted: &Path) -> Vec<String> {
    vec![
        format!(
            "Cannot open {}. No project was added. Check the path and press Enter, or press Esc to cancel.",
            attempted.display()
        ),
        "No such file or directory (os error 2)".to_string(),
    ]
}

// ---- adding ----

#[test]
fn adding_tilde_code_api_adds_an_unfolded_project_at_the_bottom() {
    let mut rig = Rig::new();
    let api = rig.dir("code/api");
    git_init(&api);
    let before = rig.screen(110, 8);
    assert!(before[3].contains("Add a project to begin"), "{before:?}");

    rig.add("~/code/api");

    rig.assert_browsing();
    assert_eq!(rig.names(), ["api"]);
    assert_eq!(selected_index(&rig.launched.app), Some(0));
    assert!(!rig.launched.app.projects.projects[0].folded);
    assert_eq!(
        rig.screen(110, 8),
        screen(
            110,
            &[
                &header("> ", "api", ""),
                "",
                "",
                "",
                "",
                "",
                "",
                SUMMARY_BROWSE_110,
            ]
        )
    );
    assert_eq!(
        String::from_utf8(rig.state()).unwrap(),
        state_json(2, &[(1, "api", &rig.stored("code/api"), true, false)])
    );
}

#[test]
fn a_second_project_goes_below_the_first_and_is_selected() {
    let mut rig = Rig::new();
    rig.dir("code/api");
    rig.dir("code/notes");

    rig.add("~/code/api");
    rig.add("~/code/notes");

    assert_eq!(rig.names(), ["api", "notes"]);
    assert_eq!(selected_index(&rig.launched.app), Some(1));
    let rows = rig.screen(110, 8);
    assert_eq!(
        rows[0],
        screen(110, &[&header("  ", "api", "  no isolation")])[0]
    );
    assert_eq!(
        rows[1],
        screen(110, &[&header("> ", "notes", "  no isolation")])[0]
    );
}

#[test]
fn a_pasted_path_with_a_trailing_newline_is_accepted() {
    let mut rig = Rig::new();
    rig.dir("code/api");

    rig.send(key('a'));
    rig.paste("~/code/api\n");
    rig.enter();

    rig.assert_browsing();
    assert_eq!(rig.names(), ["api"]);
}

#[test]
fn a_relative_path_resolves_against_the_launch_directory() {
    let mut rig = Rig::new();
    rig.dir("code/api");

    rig.add("code/api");

    assert_eq!(rig.names(), ["api"]);
    assert_eq!(
        rig.launched.app.projects.projects[0].path,
        rig.stored("code/api")
    );
}

#[test]
fn the_filesystem_root_is_accepted_with_the_name_slash() {
    let mut rig = Rig::new();

    rig.add("/");

    if matches!(rig.launched.app.mode, Mode::Input(_)) {
        eprintln!(
            "skipped: this runner cannot list /: {:?}",
            rig.input_errors()
        );
        return;
    }
    assert_eq!(rig.names(), ["/"]);
    assert_eq!(rig.launched.app.projects.projects[0].path, "/");
}

#[test]
fn adding_reads_the_project_directory_and_changes_nothing_in_it() {
    let mut rig = Rig::new();
    let api = rig.dir("code/api");
    git_init(&api);
    fs::write(api.join("README.md"), "hello\n").unwrap();
    let before = snapshot_dir(&api);

    rig.add("~/code/api");

    assert_eq!(rig.names(), ["api"]);
    assert_eq!(snapshot_dir(&api), before);
}

#[test]
fn escape_closes_the_input_and_writes_nothing() {
    let mut rig = Rig::new();
    rig.dir("code/api");
    let before = rig.state();

    rig.send(key('a'));
    rig.type_text("~/code/api");
    rig.send(press(KeyCode::Esc, KeyModifiers::NONE));

    rig.assert_browsing();
    assert!(rig.launched.app.projects.projects.is_empty());
    assert_eq!(rig.state(), before);
}

// ---- refusals stay inline ----

#[test]
fn nonexistent_path_keeps_the_input_open_with_the_os_error() {
    let mut rig = Rig::new();
    let before = rig.state();

    rig.add("~/code/nope");

    let attempted = rig.env.home().join("code/nope");
    rig.assert_refused("~/code/nope", &unresolvable(&attempted), &before);
    let rows = rig.screen(300, 8);
    assert!(rows[7].starts_with(SUMMARY_ADD_INPUT), "{rows:?}");
    assert!(
        rows[6].starts_with("Add project path: ~/code/nope"),
        "{rows:?}"
    );
    assert!(
        rows[5].starts_with("No such file or directory (os error 2)"),
        "{rows:?}"
    );
    assert!(
        rows[4].starts_with(&unresolvable(&attempted)[0]),
        "{rows:?}"
    );
}

#[test]
fn a_file_is_not_a_directory() {
    let mut rig = Rig::new();
    fs::write(rig.env.home().join("code/file.txt"), "x").unwrap();
    let before = rig.state();

    rig.add("~/code/file.txt");

    let canonical = canonical(&rig.env.home().join("code/file.txt"));
    rig.assert_refused(
        "~/code/file.txt",
        &[format!(
            "{} is not a directory. No project was added. Enter a directory path, or press Esc to cancel.",
            canonical.display()
        )],
        &before,
    );
}

#[test]
fn text_that_is_not_expanded_fails_where_it_resolves() {
    for (text, literal) in [
        ("~other", "~other"),
        ("$HOME/x", "$HOME/x"),
        ("\"~/code/api\"", "\"~/code/api\""),
    ] {
        let mut rig = Rig::new();
        rig.dir("code/api");
        let before = rig.state();

        rig.add(text);

        let attempted = rig.env.home().join(literal);
        rig.assert_refused(text, &unresolvable(&attempted), &before);
    }
}

#[test]
fn control_characters_empty_and_blank_entries_are_refused() {
    let mut rig = Rig::new();
    let before = rig.state();

    rig.send(key('a'));
    rig.paste("~/code\u{7}x");
    rig.enter();
    rig.assert_refused(
        "~/code\u{7}x",
        &["The path contains control characters. No project was added. Remove them and press Enter, or press Esc to cancel.".to_string()],
        &before,
    );

    let mut rig = Rig::new();
    rig.send(key('a'));
    rig.paste("~/code\n~/other");
    rig.enter();
    assert!(
        rig.input_errors()[0].starts_with("The path contains control characters."),
        "{:?}",
        rig.input_errors()
    );

    for text in ["", "   "] {
        let mut rig = Rig::new();
        let before = rig.state();
        rig.add(text);
        rig.assert_refused(
            text,
            &["No path entered. No project was added. Type a directory path and press Enter, or press Esc to cancel.".to_string()],
            &before,
        );
    }
}

/// Mode `000` on a directory, restored when dropped. Declared after the `TempDir` it lives in,
/// so it drops first and the directory can be removed even when an assertion panics.
struct ModeGuard(PathBuf);

impl Drop for ModeGuard {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
    }
}

#[test]
fn a_directory_that_cannot_be_listed_is_refused_unless_the_process_bypasses_permissions() {
    let mut rig = Rig::new();
    let locked = rig.dir("code/locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let _restore = ModeGuard(locked.clone());
    let before = rig.state();
    // Root reads any directory: then the add must succeed.
    let bypassed = fs::read_dir(&locked).is_ok();

    rig.add("~/code/locked");

    if bypassed {
        rig.assert_browsing();
        assert_eq!(rig.names(), ["locked"]);
    } else {
        rig.assert_refused(
            "~/code/locked",
            &[
                format!(
                    "Cannot list the contents of {}. No project was added. Fix its permissions and press Enter, or press Esc to cancel.",
                    canonical(&locked).display()
                ),
                "Permission denied (os error 13)".to_string(),
            ],
            &before,
        );
    }
}

#[test]
fn a_non_utf8_directory_cannot_be_stored() {
    let mut rig = Rig::new();
    let bad = rig
        .env
        .home()
        .join("code")
        .join(std::ffi::OsStr::from_bytes(b"bad\xff"));
    if let Err(error) = fs::create_dir(&bad) {
        eprintln!("skipped: the file system refuses the name: {error}");
        return;
    }
    // The input holds text, so the directory is reached through a link with a valid name.
    symlink(&bad, rig.env.home().join("code/link")).unwrap();
    let before = rig.state();

    rig.add("~/code/link");

    rig.assert_refused(
        "~/code/link",
        &[format!(
            "The path cannot be stored: {} is not valid UTF-8. No project was added. Rename the directory or choose another, or press Esc to cancel.",
            canonical(&bad).to_string_lossy()
        )],
        &before,
    );
}

// ---- duplicates ----

/// Seeds `api` (folded) at index 0, adds `other` so it is selected, then enters `text` and
/// checks that the existing `api` group is selected again with its fold state kept, the notice
/// shown, and nothing written.
fn assert_duplicate(prepare: impl FnOnce(&Rig), text: impl FnOnce(&Rig) -> String) {
    let env = TempEnv::new();
    fs::create_dir_all(env.home().join("code/api")).unwrap();
    fs::create_dir_all(env.home().join("code/other")).unwrap();
    let api = canonical(&env.home().join("code/api"))
        .to_str()
        .unwrap()
        .to_string();
    seed_state(&env, &state_json(2, &[(1, "api", &api, false, true)]));
    let launched = launch_in_process(&env, &env.home());
    let mut rig = Rig { env, launched };
    prepare(&rig);
    rig.add("~/code/other");
    assert_eq!(selected_index(&rig.launched.app), Some(1));
    let before = rig.state();
    let typed = text(&rig);

    rig.add(&typed);

    rig.assert_browsing();
    assert_eq!(rig.names(), ["api", "other"]);
    assert_eq!(
        selected_index(&rig.launched.app),
        Some(0),
        "typed {typed:?}"
    );
    assert!(rig.launched.app.projects.projects[0].folded);
    let notices: Vec<_> = rig
        .launched
        .app
        .notices
        .iter()
        .filter(|notice| notice.kind == NoticeKind::Project)
        .collect();
    assert_eq!(notices.len(), 1, "{:?}", rig.launched.app.notices);
    assert_eq!(
        notices[0].lines,
        [format!(
            "{api} is already registered as \"api\"; selected it"
        )]
    );
    assert_eq!(rig.state(), before);
}

fn home_path(rig: &Rig, suffix: &str) -> String {
    format!("{}/{suffix}", rig.env.home().display())
}

#[test]
fn duplicate_path_exact() {
    assert_duplicate(|_| {}, |rig| home_path(rig, "code/api"));
}

#[test]
fn duplicate_path_trailing_slash() {
    assert_duplicate(|_| {}, |rig| home_path(rig, "code/api/"));
}

#[test]
fn duplicate_path_dot_segment() {
    assert_duplicate(|_| {}, |rig| home_path(rig, "code/./api"));
}

#[test]
fn duplicate_path_parent_segment() {
    assert_duplicate(
        |rig| {
            rig.dir("code/x");
        },
        |rig| home_path(rig, "code/x/../api"),
    );
}

#[test]
fn duplicate_path_symlink() {
    assert_duplicate(
        |rig| {
            symlink(
                rig.env.home().join("code/api"),
                rig.env.home().join("code/link"),
            )
            .unwrap()
        },
        |rig| home_path(rig, "code/link"),
    );
}

#[test]
fn duplicate_path_case_variant() {
    assert_duplicate(
        |rig| match fs::create_dir(rig.env.home().join("code/API")) {
            Ok(()) => {}
            // A case-insensitive volume: `API` is `api`, and the outcome must be the same.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => panic!("cannot create code/API: {error}"),
        },
        |rig| home_path(rig, "code/API"),
    );
}

// ---- repository detection ----

#[test]
fn only_a_directory_with_its_own_git_entry_is_a_repository() {
    let mut rig = Rig::new();
    rig.dir("code/plain");
    let repo = rig.dir("code/repo");
    git_init(&repo);
    git_worktree_add(&repo, &rig.env.home().join("code/linked"));
    rig.dir("code/repo/sub");

    for name in ["plain", "repo", "linked", "repo/sub"] {
        rig.add(&format!("~/code/{name}"));
        rig.assert_browsing();
    }

    let flags: Vec<bool> = rig
        .launched
        .app
        .projects
        .projects
        .iter()
        .map(|project| project.repository)
        .collect();
    assert_eq!(flags, [false, true, true, false]);
    let rows = rig.screen(110, 8);
    let isolated: Vec<bool> = rows[..4]
        .iter()
        .map(|row| !row.contains("no isolation"))
        .collect();
    assert_eq!(isolated, [false, true, true, false], "{rows:?}");
}

// ---- saving ----

#[test]
fn a_failed_save_keeps_the_input_open_with_the_save_error() {
    let mut rig = Rig::new();
    rig.dir("code/api");
    let state_file = rig.launched.location.state_file.clone();
    fs::remove_file(&state_file).unwrap();
    fs::create_dir(&state_file).unwrap();

    rig.add("~/code/api");

    assert_eq!(rig.input_text(), "~/code/api");
    assert!(rig.launched.app.projects.projects.is_empty());
    let location: &StateLocation = &rig.launched.location;
    let summary = save_failed_lines(location, &io::Error::other("x"))[0].clone();
    let errors = rig.input_errors();
    assert_eq!(errors[0], summary);
    assert!(
        errors.len() >= 2 && errors[1..].iter().all(|line| !line.is_empty()),
        "{errors:?}"
    );
}

#[test]
fn projects_added_in_order_come_back_after_a_restart() {
    let mut rig = Rig::new();
    let api = rig.dir("code/api");
    git_init(&api);
    rig.dir("code/notes");
    rig.add("~/code/api");
    rig.add("~/code/notes");
    let Rig { env, launched } = rig;

    let launched = restart(&env, launched);

    assert_eq!(
        launched.app.projects,
        oxherd::projects::ProjectList::from(&oxherd::store::SavedState {
            version: 3,
            next_project_id: 3,
            next_session_id: 1,
            sessions: Vec::new(),
            main_session: None,
            settings: Default::default(),
            projects: vec![
                stored(1, "api", &canonical(&api), true),
                stored(
                    2,
                    "notes",
                    &canonical(&env.home().join("code/notes")),
                    false
                ),
            ],
        })
    );
    assert_eq!(selected_index(&launched.app), Some(0));
}

fn stored(id: u64, name: &str, path: &Path, repository: bool) -> oxherd::store::StoredProject {
    oxherd::store::StoredProject {
        id,
        name: name.to_string(),
        path: path.to_str().unwrap().to_string(),
        repository,
        folded: false,
    }
}

// ---- keys inside the input ----

#[test]
fn q_typed_in_the_input_is_text() {
    let mut rig = Rig::new();
    rig.send(key('a'));

    rig.send(key('q'));

    assert!(!rig.launched.app.should_quit);
    assert_eq!(rig.input_text(), "q");
}

#[test]
fn ctrl_c_in_the_input_quits_and_writes_nothing() {
    let mut rig = Rig::new();
    rig.dir("code/api");
    let before = rig.state();
    rig.send(key('a'));
    rig.type_text("~/code/api");

    rig.send(press(KeyCode::Char('c'), KeyModifiers::CONTROL));

    assert!(rig.launched.app.should_quit);
    assert!(rig.launched.app.projects.projects.is_empty());
    assert_eq!(rig.state(), before);
}

#[test]
fn tab_does_nothing_in_the_input() {
    let mut rig = Rig::new();
    rig.send(key('a'));
    rig.type_text("ab");

    rig.send(press(KeyCode::Tab, KeyModifiers::NONE));

    assert_eq!(rig.input_text(), "ab");
    assert!(!rig.launched.app.should_quit);
}

#[test]
fn the_open_input_shows_the_input_key_summary() {
    let mut rig = Rig::new();
    rig.send(key('a'));
    rig.type_text("~/co");

    let rows = rig.screen(60, 8);

    assert_eq!(rows[6], screen(60, &["Add project path: ~/co"])[0]);
    assert_eq!(rows[7], screen(60, &[SUMMARY_ADD_INPUT])[0]);
}

// ---- launch-time repository re-check ----

#[test]
fn a_repository_flag_that_changed_on_disk_is_rewritten_once_at_the_next_launch() {
    let mut rig = Rig::new();
    let api = rig.dir("code/api");
    rig.add("~/code/api");
    assert!(!rig.launched.app.projects.projects[0].repository);
    let Rig { env, launched } = rig;
    let before = read_state(&env);

    // Nothing changed: the file is not touched.
    let launched = restart(&env, launched);
    assert_eq!(read_state(&env), before);

    // The directory became a repository.
    git_init(&api);
    let before_snapshot = snapshot_dir(&api);
    let launched = restart(&env, launched);

    assert!(launched.app.projects.projects[0].repository);
    assert_eq!(
        String::from_utf8(read_state(&env)).unwrap(),
        state_json(
            2,
            &[(1, "api", canonical(&api).to_str().unwrap(), true, false)]
        )
    );
    assert_eq!(snapshot_dir(&api), before_snapshot);
    let rows = {
        let mut launched = launched;
        render_lines(&mut launched.app, &launched.services, 110, 8)
    };
    assert_eq!(rows[0], screen(110, &[&header("> ", "api", "")])[0]);
}

// ---- navigating and folding ----

/// What the header of a project whose directory is not on disk shows after its name (010).
const MISSING: &str = "  missing";
const TAIL: &str = "  Starting 0  Working 0  Waiting 0  Idle 0  Exited 0";
const NO_SESSIONS_TAIL: &str = "  no sessions · n New session";

fn down(rig: &mut Rig) {
    rig.send(press(KeyCode::Down, KeyModifiers::NONE));
}

fn up(rig: &mut Rig) {
    rig.send(press(KeyCode::Up, KeyModifiers::NONE));
}

/// `api` (repository), `notes` (folded, not a repository), `web` (repository).
const THREE: [(&str, bool, bool); 3] = [
    ("api", true, false),
    ("notes", false, true),
    ("web", true, false),
];

fn three_projects() -> Rig {
    Rig::seeded(&THREE)
}

/// The three projects, with `count` session records in project 1.
fn three_projects_with_sessions(count: u64) -> Rig {
    let names: Vec<String> = (1..=count).map(|n| format!("session-{n}")).collect();
    let sessions: Vec<(u64, u64, &str)> = names
        .iter()
        .zip(1u64..)
        .map(|(name, id)| (id, 1, name.as_str()))
        .collect();
    Rig::seeded_with_sessions(&THREE, &sessions)
}

#[test]
fn seeded_projects_launch_with_the_first_selected_and_the_fold_state_shown() {
    let mut rig = three_projects();

    assert_eq!(selected_index(&rig.launched.app), Some(0));
    assert_eq!(
        rig.screen(120, 8),
        screen(
            120,
            &[
                &format!("> ▾ api{MISSING}{TAIL}{NO_SESSIONS_TAIL}"),
                &format!("  ▸ notes{MISSING}{TAIL}  no isolation{NO_SESSIONS_TAIL}"),
                &format!("  ▾ web{MISSING}{TAIL}{NO_SESSIONS_TAIL}"),
                "",
                "",
                "",
                "",
                SUMMARY_BROWSE_120,
            ]
        )
    );
}

#[test]
fn the_selection_stops_at_both_ends_and_j_k_match_the_arrows() {
    let mut rig = three_projects();

    for _ in 0..5 {
        down(&mut rig);
    }
    assert_eq!(selected_index(&rig.launched.app), Some(2));
    for _ in 0..5 {
        up(&mut rig);
    }
    assert_eq!(selected_index(&rig.launched.app), Some(0));

    rig.send(key('j'));
    assert_eq!(selected_index(&rig.launched.app), Some(1));
    rig.send(key('j'));
    rig.send(key('j'));
    assert_eq!(selected_index(&rig.launched.app), Some(2));
    rig.send(key('k'));
    assert_eq!(selected_index(&rig.launched.app), Some(1));
}

#[test]
fn navigating_writes_nothing() {
    let mut rig = three_projects();
    let before = rig.state();

    down(&mut rig);
    rig.send(key('j'));
    up(&mut rig);
    rig.send(key('k'));

    assert_eq!(rig.state(), before);
}

#[test]
fn fold_toggles_the_selected_project_keeps_its_counts_and_is_saved() {
    let mut rig = three_projects();

    rig.send(key('f'));

    assert_eq!(selected_index(&rig.launched.app), Some(0));
    let rows = rig.screen(110, 8);
    assert_eq!(
        rows[0],
        screen(110, &[&format!("> ▸ api{MISSING}{TAIL}{NO_SESSIONS_TAIL}")])[0]
    );
    assert_eq!(
        String::from_utf8(rig.state()).unwrap(),
        state_json_written(
            4,
            &[
                (1, "api", "/srv/p/api", true, true),
                (2, "notes", "/srv/p/notes", false, true),
                (3, "web", "/srv/p/web", true, false),
            ]
        )
    );

    rig.send(key('f'));

    let rows = rig.screen(110, 8);
    assert_eq!(
        rows[0],
        screen(110, &[&format!("> ▾ api{MISSING}{TAIL}{NO_SESSIONS_TAIL}")])[0]
    );
    assert!(!rig.launched.app.projects.projects[0].folded);
}

#[test]
fn the_fold_state_comes_back_after_a_restart() {
    let mut rig = three_projects();
    rig.send(key('f'));
    down(&mut rig);
    rig.send(key('f'));
    let Rig { env, launched } = rig;

    let launched = restart(&env, launched);

    let folded: Vec<bool> = launched
        .app
        .projects
        .projects
        .iter()
        .map(|project| project.folded)
        .collect();
    assert_eq!(folded, [true, false, false]);
    assert_eq!(selected_index(&launched.app), Some(0));
}

#[test]
fn keys_without_a_browse_action_change_nothing() {
    let mut rig = three_projects();
    let app_before = rig.launched.app.clone();
    let state_before = rig.state();

    for event in [
        key('z'),
        key('F'),
        key('x'),
        key('A'),
        press(KeyCode::Enter, KeyModifiers::NONE),
    ] {
        rig.send(event);
    }

    assert_eq!(rig.launched.app, app_before);
    assert_eq!(rig.state(), state_before);
}

#[test]
fn a_failed_fold_save_leaves_the_list_and_raises_the_save_notice() {
    let mut rig = three_projects();
    let state_file = rig.launched.location.state_file.clone();
    fs::remove_file(&state_file).unwrap();
    fs::create_dir(&state_file).unwrap();
    let list_before = rig.launched.app.projects.clone();

    rig.send(key('f'));

    assert_eq!(rig.launched.app.projects, list_before);
    let notices = &rig.launched.app.notices;
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::StateWrite);
    let summary = save_failed_lines(&rig.launched.location, &io::Error::other("x"))[0].clone();
    assert_eq!(notices[0].lines[0], summary);
    assert!(notices[0].lines.len() >= 2, "{:?}", notices[0].lines);
}

// ---- long names and scrolling ----

#[test]
fn the_longest_valid_name_is_truncated_with_an_ellipsis_and_never_wraps() {
    // 255 characters is the longest name saved state accepts (a 300-character name would make the
    // file damaged), and it is far wider than either screen.
    let name = "x".repeat(255);
    let mut rig = Rig::seeded(&[(&name, true, false)]);

    // 110 columns: 4 + name + 90 columns of tail (the `missing` word included), so the name keeps
    // 15 characters and `…`.
    let rows = rig.screen(110, 8);
    let expected = format!("> ▾ {}…{MISSING}{TAIL}{NO_SESSIONS_TAIL}", "x".repeat(15));
    assert_eq!(rows[0], screen(110, &[&expected])[0]);
    assert!(rows[1].trim().is_empty(), "{rows:?}");

    // 80 columns: no room for any of the name, so it is `…`, and the row is clipped.
    let rows = rig.screen(80, 8);
    let full = format!("> ▾ …{MISSING}{TAIL}{NO_SESSIONS_TAIL}");
    let clipped: String = full.chars().take(80).collect();
    assert_eq!(rows[0], clipped);
    assert!(rows[1].trim().is_empty(), "{rows:?}");
}

#[test]
fn thirty_projects_in_eight_rows_keep_the_selection_visible_with_minimal_scrolling() {
    let names: Vec<String> = (1..=30).map(|n| format!("p{n:02}")).collect();
    let projects: Vec<(&str, bool, bool)> = names
        .iter()
        .map(|name| (name.as_str(), true, false))
        .collect();
    let mut rig = Rig::seeded(&projects);
    let height = 7; // 8 rows minus the key summary

    // After each move: the offset a minimal scroll gives, and the selected header on screen.
    let mut expected_offset = 0usize;
    let mut check = |rig: &mut Rig, selected: usize| {
        if selected < expected_offset {
            expected_offset = selected;
        } else if selected >= expected_offset + height {
            expected_offset = selected + 1 - height;
        }
        let rows = rig.screen(110, 8);
        assert_eq!(selected_index(&rig.launched.app), Some(selected));
        assert_eq!(rig.launched.app.offset, expected_offset);
        let marked: Vec<&String> = rows[..height]
            .iter()
            .filter(|r| r.starts_with("> "))
            .collect();
        assert_eq!(marked.len(), 1, "{rows:?}");
        assert!(
            marked[0].contains(&format!(" p{:02} ", selected + 1)),
            "{rows:?}"
        );
        assert!(
            rows[0].contains(&format!(" p{:02} ", expected_offset + 1)),
            "{rows:?}"
        );
    };

    check(&mut rig, 0);
    for selected in 1..30 {
        down(&mut rig);
        check(&mut rig, selected);
    }
    for selected in (0..29).rev() {
        up(&mut rig);
        check(&mut rig, selected);
    }
    assert_eq!(rig.launched.app.offset, 0);
}

// ---- renaming ----

/// Deletes the whole text of the open input.
fn clear_input(rig: &mut Rig) {
    for _ in 0..rig.input_text().chars().count() {
        rig.send(press(KeyCode::Backspace, KeyModifiers::NONE));
    }
}

/// `r`, the pre-filled name replaced by `text`, `Enter`.
fn rename(rig: &mut Rig, text: &str) {
    rig.send(key('r'));
    clear_input(rig);
    rig.type_text(text);
    rig.enter();
}

fn name_empty(old: &str) -> String {
    format!(
        "The name is empty. The name \"{old}\" was kept. Type a name and press Enter, or press Esc to cancel."
    )
}

fn name_control(old: &str) -> String {
    format!(
        "The name contains control characters. The name \"{old}\" was kept. Remove them and press Enter, or press Esc to cancel."
    )
}

fn name_long(old: &str, length: usize) -> String {
    format!(
        "The name is longer than 255 characters ({length}). The name \"{old}\" was kept. Shorten it and press Enter, or press Esc to cancel."
    )
}

#[test]
fn rename_opens_prefilled_with_the_cursor_at_the_end_and_the_new_name_survives_a_restart() {
    let mut rig = three_projects();

    rig.send(key('r'));

    let Mode::Input(prompt) = &rig.launched.app.mode else {
        panic!(
            "expected the rename input, found {:?}",
            rig.launched.app.mode
        );
    };
    assert_eq!(prompt.input.text, "api");
    assert_eq!(prompt.input.cursor, 3);
    assert!(prompt.errors.is_empty());
    let rows = rig.screen(110, 8);
    assert_eq!(rows[6], screen(110, &["Rename project: api"])[0]);
    assert_eq!(rows[7], screen(110, &[SUMMARY_INPUT])[0]);

    clear_input(&mut rig);
    rig.type_text("billing api");
    rig.enter();

    rig.assert_browsing();
    assert_eq!(rig.names(), ["billing api", "notes", "web"]);
    assert_eq!(selected_index(&rig.launched.app), Some(0));
    assert_eq!(
        String::from_utf8(rig.state()).unwrap(),
        state_json_written(
            4,
            &[
                (1, "billing api", "/srv/p/api", true, false),
                (2, "notes", "/srv/p/notes", false, true),
                (3, "web", "/srv/p/web", true, false),
            ]
        )
    );
    let Rig { env, launched } = rig;

    let launched = restart(&env, launched);

    let names: Vec<&str> = launched
        .app
        .projects
        .projects
        .iter()
        .map(|project| project.name.as_str())
        .collect();
    assert_eq!(names, ["billing api", "notes", "web"]);
}

#[test]
fn a_name_that_is_empty_blank_with_control_characters_or_too_long_is_refused_inline() {
    // Each case: how the input text is replaced, the exact inline text, and the text left open.
    let cases: [(&str, String); 4] = [
        ("", name_empty("api")),
        ("   ", name_empty("api")),
        ("a\nb", name_control("api")),
        (&"x".repeat(256), name_long("api", 256)),
    ];
    for (text, expected) in cases {
        let mut rig = three_projects();
        let state_before = rig.state();
        rig.send(key('r'));
        clear_input(&mut rig);
        rig.paste(text);

        rig.enter();

        assert_eq!(
            rig.input_errors(),
            std::slice::from_ref(&expected),
            "for {text:?}"
        );
        assert_eq!(rig.input_text(), text);
        assert_eq!(rig.names(), ["api", "notes", "web"]);
        assert_eq!(rig.state(), state_before);
        let rows = rig.screen(110, 8);
        assert!(
            rows.iter().any(|row| row.starts_with("Rename project: ")),
            "{rows:?}"
        );
    }
}

#[test]
fn the_longest_name_is_accepted() {
    let mut rig = three_projects();
    let name = "x".repeat(255);

    rename(&mut rig, &name);

    rig.assert_browsing();
    assert_eq!(rig.launched.app.projects.projects[0].name, name);
}

#[test]
fn a_name_that_is_unchanged_after_trimming_closes_the_input_and_writes_nothing() {
    let mut rig = three_projects();
    let state_before = rig.state();

    rig.send(key('r'));
    rig.type_text("  ");
    rig.enter();

    rig.assert_browsing();
    assert_eq!(rig.names(), ["api", "notes", "web"]);
    assert_eq!(rig.state(), state_before);
}

#[test]
fn escape_closes_the_rename_input_and_changes_nothing() {
    let mut rig = three_projects();
    let state_before = rig.state();

    rig.send(key('r'));
    rig.type_text("zzz");
    rig.send(press(KeyCode::Esc, KeyModifiers::NONE));

    rig.assert_browsing();
    assert_eq!(rig.names(), ["api", "notes", "web"]);
    assert_eq!(rig.state(), state_before);
}

#[test]
fn a_failed_rename_save_keeps_the_input_with_the_save_error_and_the_old_name() {
    let mut rig = three_projects();
    let state_file = rig.launched.location.state_file.clone();
    fs::remove_file(&state_file).unwrap();
    fs::create_dir(&state_file).unwrap();

    rename(&mut rig, "billing");

    assert_eq!(rig.input_text(), "billing");
    let summary = save_failed_lines(&rig.launched.location, &io::Error::other("x"))[0].clone();
    assert_eq!(rig.input_errors()[0], summary);
    assert!(rig.input_errors().len() >= 2, "{:?}", rig.input_errors());
    assert_eq!(rig.names(), ["api", "notes", "web"]);
}

#[test]
fn r_with_no_projects_does_nothing() {
    let mut rig = Rig::new();

    rig.send(key('r'));

    rig.assert_browsing();
}

// ---- removing ----

/// Gives project `id` `working` working sessions after the launch (they appear while a
/// confirmation is open).
fn with_working(rig: &mut Rig, id: u64, working: u64) {
    rig.launched.app.sessions = working_sessions(id, working);
}

fn refused(name: &str, sessions: &str) -> String {
    format!(
        "Cannot remove \"{name}\": it has {sessions}. Nothing was changed. Delete its sessions first."
    )
}

fn assert_confirming(rig: &Rig, id: u64) {
    assert_eq!(rig.launched.app.mode, Mode::ConfirmRemove(ProjectId(id)));
}

#[test]
fn removing_with_y_drops_the_group_selects_the_next_one_and_survives_a_restart() {
    let mut rig = three_projects();
    down(&mut rig);

    rig.send(key('X'));
    assert_confirming(&rig, 2);
    let rows = rig.screen(110, 8);
    assert_eq!(
        rows[6],
        screen(
            110,
            &["Remove project \"notes\" from oxherd? Files in /srv/p/notes are not touched."]
        )[0]
    );
    assert_eq!(rows[7], screen(110, &[SUMMARY_CONFIRM])[0]);
    rig.send(key('y'));

    rig.assert_browsing();
    assert_eq!(rig.names(), ["api", "web"]);
    assert_eq!(selected_index(&rig.launched.app), Some(1));
    assert_eq!(
        String::from_utf8(rig.state()).unwrap(),
        state_json_written(
            4,
            &[
                (1, "api", "/srv/p/api", true, false),
                (3, "web", "/srv/p/web", true, false),
            ]
        )
    );
    let Rig { env, launched } = rig;

    let launched = restart(&env, launched);

    assert_eq!(launched.app.projects.projects.len(), 2);
    assert_eq!(launched.app.projects.next_id, 4);
}

#[test]
fn removing_the_last_project_in_the_list_selects_the_previous_one() {
    let mut rig = three_projects();
    down(&mut rig);
    down(&mut rig);

    rig.send(press(KeyCode::Char('X'), KeyModifiers::SHIFT));
    rig.send(key('y'));

    assert_eq!(rig.names(), ["api", "notes"]);
    assert_eq!(selected_index(&rig.launched.app), Some(1));
}

#[test]
fn removing_the_only_project_shows_the_hint_and_the_empty_summary() {
    let mut rig = Rig::seeded(&[("api", true, false)]);

    rig.send(key('X'));
    rig.send(key('y'));

    rig.assert_browsing();
    assert_eq!(rig.launched.app.selected, None);
    let rows = rig.screen(110, 8);
    assert!(
        rows.iter()
            .any(|row| row.trim() == "Add a project to begin"),
        "{rows:?}"
    );
    assert_eq!(rows[7], screen(110, &[SUMMARY_EMPTY])[0]);
    assert_eq!(
        String::from_utf8(rig.state()).unwrap(),
        state_json_written(2, &[])
    );
}

#[test]
fn removing_a_project_leaves_its_directory_byte_identical() {
    let mut rig = Rig::new();
    let api = rig.dir("code/api");
    fs::write(api.join("main.rs"), "fn main() {}\n").unwrap();
    git_init(&api);
    rig.add("code/api");
    let before = snapshot_dir(&api);

    rig.send(key('X'));
    rig.send(key('y'));

    assert!(rig.names().is_empty());
    assert_eq!(snapshot_dir(&api), before);
}

#[test]
fn n_enter_escape_shift_y_and_x_cancel_the_removal() {
    for event in [
        key('n'),
        press(KeyCode::Enter, KeyModifiers::NONE),
        press(KeyCode::Esc, KeyModifiers::NONE),
        press(KeyCode::Char('Y'), KeyModifiers::SHIFT),
        press(KeyCode::Char('X'), KeyModifiers::SHIFT),
    ] {
        let mut rig = three_projects();
        let list_before = rig.launched.app.projects.clone();
        let state_before = rig.state();
        rig.send(key('X'));
        assert_confirming(&rig, 1);

        rig.send(event.clone());

        rig.assert_browsing();
        assert_eq!(rig.launched.app.projects, list_before, "after {event:?}");
        assert_eq!(rig.state(), state_before);
    }
}

#[test]
fn three_sessions_refuse_without_a_confirmation() {
    let mut rig = three_projects_with_sessions(3);
    let state_before = rig.state();

    rig.send(key('X'));

    rig.assert_browsing();
    let notices = &rig.launched.app.notices;
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::Project);
    assert_eq!(notices[0].lines, [refused("api", "3 sessions")]);
    assert_eq!(rig.names(), ["api", "notes", "web"]);
    assert_eq!(rig.state(), state_before);
    let rows = rig.screen(110, 8);
    assert_eq!(rows[6], screen(110, &[&refused("api", "3 sessions")])[0]);
    assert_eq!(rows[7], screen(110, &[SUMMARY_BROWSE_110])[0]);
}

#[test]
fn three_sessions_refuse_names_one_session_in_the_singular() {
    let mut rig = three_projects_with_sessions(1);

    rig.send(key('X'));

    assert_eq!(
        rig.launched.app.notices[0].lines,
        [refused("api", "1 session")]
    );
}

#[test]
fn sessions_that_appear_between_x_and_y_refuse_the_removal() {
    let mut rig = three_projects();
    let state_before = rig.state();
    rig.send(key('X'));
    assert_confirming(&rig, 1);

    with_working(&mut rig, 1, 2);
    rig.send(key('y'));

    rig.assert_browsing();
    assert_eq!(
        rig.launched.app.notices[0].lines,
        [refused("api", "2 sessions")]
    );
    assert_eq!(rig.names(), ["api", "notes", "web"]);
    assert_eq!(rig.state(), state_before);
}

#[test]
fn a_failed_removal_save_keeps_the_project_and_raises_the_save_notice() {
    let mut rig = three_projects();
    let state_file = rig.launched.location.state_file.clone();
    fs::remove_file(&state_file).unwrap();
    fs::create_dir(&state_file).unwrap();

    rig.send(key('X'));
    rig.send(key('y'));

    rig.assert_browsing();
    assert_eq!(rig.names(), ["api", "notes", "web"]);
    let notices = &rig.launched.app.notices;
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NoticeKind::StateWrite);
    let summary = save_failed_lines(&rig.launched.location, &io::Error::other("x"))[0].clone();
    assert_eq!(notices[0].lines[0], summary);
}

#[test]
fn ctrl_c_in_the_confirmation_quits_without_removing() {
    let mut rig = three_projects();
    let state_before = rig.state();
    rig.send(key('X'));

    rig.send(press(KeyCode::Char('c'), KeyModifiers::CONTROL));

    assert!(rig.launched.app.should_quit);
    assert_eq!(rig.names(), ["api", "notes", "web"]);
    assert_eq!(rig.state(), state_before);
}

#[test]
fn paste_resize_and_mouse_events_leave_the_confirmation_showing() {
    let mut rig = three_projects();
    rig.send(key('X'));

    rig.send(Event::Paste("y".to_string()));
    rig.send(Event::Resize(110, 8));
    rig.send(Event::FocusLost);
    rig.send(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        column: 0,
        row: 0,
        modifiers: KeyModifiers::NONE,
    }));

    assert_confirming(&rig, 1);
    let rows = rig.screen(110, 8);
    assert_eq!(rows[7], screen(110, &[SUMMARY_CONFIRM])[0]);
    assert_eq!(rig.names(), ["api", "notes", "web"]);
}

#[test]
fn x_with_no_projects_does_nothing() {
    let mut rig = Rig::new();

    rig.send(key('X'));

    rig.assert_browsing();
    assert!(rig.launched.app.notices.is_empty());
}

// ---- cross-story guarantees (SC-003, SC-004, SC-005) ----

#[test]
fn a_scripted_sequence_of_changes_restarts_as_an_equal_list() {
    let mut rig = Rig::new();
    git_init(&rig.dir("code/api"));
    rig.dir("code/notes");
    rig.dir("code/web");
    rig.add("code/api");
    rig.add("code/notes");
    rig.add("code/web");
    // The last add left `web` selected.
    up(&mut rig);
    rename(&mut rig, "docs");
    rig.send(key('f'));
    up(&mut rig);
    rig.send(key('X'));
    rig.send(key('y'));
    assert_eq!(rig.names(), ["docs", "web"]);

    // The removed path is registered again: it goes to the bottom under a new id.
    rig.add("code/api");

    let list = rig.launched.app.projects.clone();
    assert_eq!(rig.names(), ["docs", "web", "api"]);
    assert_eq!(list.projects[2].id, ProjectId(4));
    assert_eq!(list.next_id, 5);
    assert!(list.projects[0].folded);
    assert!(list.projects[2].repository);
    let Rig { env, launched } = rig;

    let launched = restart(&env, launched);

    assert_eq!(launched.app.projects, list);
}

/// One change of the project list, driven through key events.
type Operation = fn(&mut Rig);

fn add_operation(rig: &mut Rig) {
    rig.dir("code/new");
    rig.add("code/new");
}

fn rename_operation(rig: &mut Rig) {
    rename(rig, "renamed");
}

fn fold_operation(rig: &mut Rig) {
    rig.send(key('f'));
}

fn remove_operation(rig: &mut Rig) {
    rig.send(key('X'));
    rig.send(key('y'));
}

#[test]
fn a_write_stopped_after_any_step_leaves_a_loadable_file_and_a_consistent_list() {
    let operations: [(&str, Operation); 4] = [
        ("add", add_operation),
        ("rename", rename_operation),
        ("fold", fold_operation),
        ("remove", remove_operation),
    ];
    let steps = [
        WriteStep::TempCreated,
        WriteStep::TempWritten,
        WriteStep::TempFlushed,
        WriteStep::Renamed,
        WriteStep::DirFlushed,
    ];
    for (name, operation) in operations {
        for step in steps {
            let context = format!("{name} stopped after {step:?}");
            let mut rig = three_projects();
            let location = rig.launched.services.location.clone();
            let old_list = rig.launched.app.projects.clone();
            let old_bytes = rig.state();
            rig.launched.services.sink =
                Box::new(FileSink::with_hook(location.clone(), move |reached| {
                    if reached == step {
                        Err(io::Error::other("injected"))
                    } else {
                        Ok(())
                    }
                }));

            operation(&mut rig);

            let LoadOutcome::Valid(on_disk) =
                store::load(&location.state_file, &location.worktrees)
            else {
                panic!("state.json is not Valid: {context}");
            };
            let unconfirmed = Notice::save_unconfirmed(&location, &io::Error::other("injected"));
            if step == WriteStep::Renamed || step == WriteStep::DirFlushed {
                // The rename happened: the file holds the new list, so the screen shows it too.
                assert_ne!(rig.launched.app.projects, old_list, "{context}");
                assert_eq!(
                    on_disk,
                    SavedState::from((
                        &rig.launched.app.projects,
                        &rig.launched.app.sessions,
                        &rig.launched.app.settings,
                    )),
                    "{context}"
                );
                assert!(rig.launched.app.notices.contains(&unconfirmed), "{context}");
            } else {
                assert_eq!(rig.launched.app.projects, old_list, "{context}");
                assert_eq!(rig.state(), old_bytes, "{context}");
                assert!(
                    !rig.launched.app.notices.contains(&unconfirmed),
                    "{context}"
                );
            }
        }
    }
}

#[test]
fn a_full_add_fold_rename_remove_cycle_leaves_the_project_directory_byte_identical() {
    let mut rig = Rig::new();
    let api = rig.dir("code/api");
    fs::create_dir_all(api.join("src/nested")).unwrap();
    fs::write(api.join("src/nested/main.rs"), "fn main() {}\n").unwrap();
    fs::write(api.join("README.md"), "# api\n").unwrap();
    git_init(&api);
    let before = snapshot_dir(&api);

    rig.add("code/api");
    rig.send(key('f'));
    rename(&mut rig, "service");
    rig.send(key('f'));
    rig.send(key('X'));
    rig.send(key('y'));

    assert!(rig.names().is_empty());
    assert_eq!(snapshot_dir(&api), before);
}

#[test]
fn a_v2_state_file_launches_without_a_notice_and_its_bytes_are_unchanged() {
    let env = TempEnv::new();
    let v2 = state_json_v2(
        3,
        &[
            (1, "api", "/srv/p/api", true, false),
            (2, "notes", "/srv/p/notes", false, true),
        ],
    );
    seed_state(&env, &v2);

    let launched = launch_in_process(&env, &env.home());

    assert!(
        launched
            .app
            .notices
            .iter()
            .all(|notice| notice.kind != NoticeKind::DamagedState),
        "{:?}",
        launched.app.notices
    );
    assert!(launched.app.sessions.sessions.is_empty());
    assert_eq!(launched.app.sessions.next_id, 1);
    assert_eq!(launched.app.projects.projects.len(), 2);
    assert_eq!(read_state(&env), v2.as_bytes());
    // No damaged copy was made either.
    let entries: Vec<String> = fs::read_dir(launched.location.dir.as_path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        entries.iter().all(|name| !name.contains("damaged")),
        "{entries:?}"
    );
}
