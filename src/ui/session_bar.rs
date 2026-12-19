//! The bottom session bar's pure model: which entries it holds and how they read.

use std::collections::{BTreeMap, BTreeSet};

use ratatui::text::Span;

use super::render::status_symbol;
use super::{App, Attachment};
use crate::session_host::Handle;
use crate::session_host::bar::{BarEntry, SessionBar};
use crate::sessions::unassigned::display_host_name;
use crate::sessions::{SessionId, SessionStatus};
use crate::ui::keys::{HostKeys, Key};

/// The project shown for the Main session.
const MAIN_PROJECT: &str = "oxherd";
/// The name shown for the Main session.
const MAIN_NAME: &str = "Main";
/// The project shown for an Unassigned session.
const UNASSIGNED_PROJECT: &str = "Unassigned";

/// One session of the bar list (data-model.md `BarSubject`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarSubject {
    pub attachment: Attachment,
    pub name: String,
    pub project: String,
    pub status: SessionStatus,
}

impl BarSubject {
    /// The host handle of the session.
    pub fn handle(&self) -> Handle {
        self.attachment.handle()
    }
}

/// Every session the bar shows, in main-list order (FR-002): Main, then the sessions of each
/// project in project order with the folding ignored, then the Unassigned sessions. Exited
/// sessions stay.
pub fn bar_list(app: &App) -> Vec<BarSubject> {
    let main = app.main.iter().map(|main| BarSubject {
        attachment: Attachment::Main,
        name: MAIN_NAME.to_string(),
        project: MAIN_PROJECT.to_string(),
        status: main.status,
    });
    let sessions = app.projects.projects.iter().flat_map(|project| {
        app.sessions
            .in_project(project.id)
            .map(|session| BarSubject {
                attachment: Attachment::Session(session.id),
                name: session.name.clone(),
                project: project.name.clone(),
                status: session.status,
            })
    });
    let unassigned = app.unassigned.rows().iter().map(|row| BarSubject {
        attachment: Attachment::Unassigned(row.handle.clone()),
        name: display_host_name(row.handle.as_str()),
        project: UNASSIGNED_PROJECT.to_string(),
        status: row.status,
    });
    main.chain(sessions).chain(unassigned).collect()
}

/// `<glyph> <name> <Status>`, plus ` · <project>` when `shared` (the name is also another
/// session's). The Starting glyph is the static one: an animated glyph would change the text at
/// every frame (plan P-A3).
pub fn entry_text(subject: &BarSubject, shared: bool) -> String {
    let (glyph, word, _) = status_symbol(subject.status);
    let mut text = format!("{glyph} {} {word}", subject.name);
    if shared {
        text.push_str(&format!(" · {}", subject.project));
    }
    text
}

/// The text of every entry of `list`, with the project added to each name that two or more
/// entries share (FR-003).
pub fn with_suffixes(list: &[BarSubject]) -> Vec<String> {
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for subject in list {
        *seen.entry(subject.name.as_str()).or_default() += 1;
    }
    list.iter()
        .map(|subject| entry_text(subject, seen[subject.name.as_str()] > 1))
        .collect()
}

/// The sessions a switch may land on (data-model.md `SwitchCycle`, FR-010), in bar order: not
/// Exited (Main included), not being stopped, and, for an Unassigned session, Working.
pub fn switch_cycle(
    list: &[BarSubject],
    stopping: &BTreeSet<SessionId>,
    unassigned_stops: &BTreeSet<Handle>,
) -> Vec<Handle> {
    list.iter()
        .filter(|subject| subject.status != SessionStatus::Exited)
        .filter(|subject| match &subject.attachment {
            Attachment::Main => true,
            Attachment::Session(id) => !stopping.contains(id),
            Attachment::Unassigned(handle) => {
                subject.status == SessionStatus::Working && !unassigned_stops.contains(handle)
            }
        })
        .map(BarSubject::handle)
        .collect()
}

/// The first cycle member after `attached` in bar order, wrapping to the start; `None` when no
/// member other than `attached` exists.
pub fn next(list: &[BarSubject], cycle: &[Handle], attached: &Handle) -> Option<Handle> {
    neighbour(list, cycle, attached, false)
}

/// The first cycle member before `attached` in bar order, wrapping to the end; `None` when no
/// member other than `attached` exists.
pub fn previous(list: &[BarSubject], cycle: &[Handle], attached: &Handle) -> Option<Handle> {
    neighbour(list, cycle, attached, true)
}

fn neighbour(
    list: &[BarSubject],
    cycle: &[Handle],
    attached: &Handle,
    backwards: bool,
) -> Option<Handle> {
    let len = list.len();
    // An attached session that the list does not hold starts the search at the matching end.
    let start = list
        .iter()
        .position(|subject| subject.handle() == *attached);
    (1..=len)
        .map(|step| match (start, backwards) {
            (Some(at), false) => (at + step) % len,
            (Some(at), true) => (at + len - step % len) % len,
            (None, false) => step - 1,
            (None, true) => len - step,
        })
        .map(|index| list[index].handle())
        .find(|handle| handle != attached && cycle.contains(handle))
}

/// The cells between two entries.
const SEPARATOR_WIDTH: usize = 2;
/// The cells the attached entry gains: the padding of its pill, or its `[` and `]` at Mono.
const ATTACHED_PADDING: usize = 2;
/// The widest client the first bar of a new session is written for: its one entry always fits.
const UNBOUNDED: u16 = u16::MAX;

fn text_width(text: &str) -> usize {
    Span::raw(text).width()
}

/// The cells of `<N ` or ` N>`; a side with nothing hidden shows nothing.
fn count_width(hidden: usize) -> usize {
    if hidden == 0 {
        0
    } else {
        hidden.to_string().len() + 2
    }
}

/// The cells of the hints in front of the entries (contracts/status-bar.md §1), in the pill form
/// of Rgb and Indexed256. Mono is one cell narrower, so a bar that fits here fits at every depth.
/// The hints are never cut.
pub fn hints_width(keys: HostKeys) -> usize {
    let key = |key: Key| text_width(&key.describe());
    // The Detach key sits in a pill padded by one cell on each side.
    key(keys.detach)
        + 2
        + "Detach  ".len()
        + key(keys.previous)
        + " Prev  ".len()
        + key(keys.next)
        + " Next  ".len()
}

/// The run of entries a crowded bar shows (contracts/status-bar.md §2): `start..end` of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub start: usize,
    pub end: usize,
    /// The text of the one visible entry when it was cut to fit, ending in `…`.
    pub cut: Option<String>,
    /// Whether `<N ` is drawn: `start` entries are hidden and the count fits.
    pub show_left: bool,
    /// Whether ` N>` is drawn: the entries from `end` on are hidden and the count fits.
    pub show_right: bool,
}

/// The first characters of `text` that, with `…`, take at most `room` cells.
fn cut_to(text: &str, room: usize) -> String {
    let mut width = 0;
    let mut cut = String::new();
    for ch in text.chars() {
        let cells = text_width(ch.encode_utf8(&mut [0; 4]));
        if width + cells > room {
            break;
        }
        width += cells;
        cut.push(ch);
    }
    cut.push('…');
    cut
}

/// Chooses the entries of `texts` to show in `avail` cells (the client width less the hints).
/// `attached` is the index of the marked entry; it is always in the run.
///
/// With room for all, every entry shows and no count does. Otherwise the run starts with the
/// attached entry and takes the right neighbour, then the left one, again and again; a neighbour
/// joins only if the run, the separators and the counts it still needs take at most `avail`
/// cells. An attached entry that does not fit with its counts is cut to `…` form, so the counts
/// stay (`contracts/status-bar.md` §2 step 3 leaves them out; they stay here whenever the room
/// allows, so that hidden plus visible add up to the list, SC-001). With no room for the counts
/// the entry is cut to fit alone and none shows.
pub fn window(texts: &[String], attached: Option<usize>, avail: usize) -> Window {
    let len = texts.len();
    let widths: Vec<usize> = texts
        .iter()
        .enumerate()
        .map(|(index, text)| {
            text_width(text)
                + if attached == Some(index) {
                    ATTACHED_PADDING
                } else {
                    0
                }
        })
        .collect();
    let run = |start: usize, end: usize| {
        widths[start..end].iter().sum::<usize>() + SEPARATOR_WIDTH * (end - start).saturating_sub(1)
    };
    let needed =
        |start: usize, end: usize| run(start, end) + count_width(start) + count_width(len - end);
    if len == 0 || run(0, len) <= avail {
        return Window {
            start: 0,
            end: len,
            cut: None,
            show_left: false,
            show_right: false,
        };
    }
    let anchor = attached.unwrap_or(0);
    let (mut start, mut end) = (anchor, anchor + 1);
    loop {
        let mut grew = false;
        if end < len && needed(start, end + 1) <= avail {
            end += 1;
            grew = true;
        }
        if start > 0 && needed(start - 1, end) <= avail {
            start -= 1;
            grew = true;
        }
        if !grew {
            break;
        }
    }
    let mut window = Window {
        start,
        end,
        cut: None,
        show_left: start > 0,
        show_right: end < len,
    };
    if end - start == 1 && needed(start, end) > avail {
        // The attached entry and its counts do not fit together. The entry gives way, so the
        // counts stay when the room allows them; with no room for them the entry is cut to fit
        // alone (it is left whole when it fits alone).
        let padding = if attached == Some(anchor) {
            ATTACHED_PADDING
        } else {
            0
        };
        let reserve = count_width(start) + count_width(len - end);
        if avail > reserve + padding {
            window.cut = Some(cut_to(&texts[anchor], avail - reserve - padding - 1));
        } else {
            window.show_left = false;
            window.show_right = false;
            if widths[anchor] > avail {
                window.cut = Some(cut_to(&texts[anchor], avail.saturating_sub(padding + 1)));
            }
        }
    }
    window
}

/// The bar the host holds for the session `attached` in a client `width` cells wide: the entries
/// that fit, the attached one marked, and the counts of those hidden at each end. `next` and
/// `previous` are the switch targets of its key table.
pub fn session_bar(
    list: &[BarSubject],
    attached: &Handle,
    keys: HostKeys,
    width: u16,
    next: Option<Handle>,
    previous: Option<Handle>,
) -> SessionBar {
    let texts = with_suffixes(list);
    let marked = list
        .iter()
        .position(|subject| subject.handle() == *attached);
    let avail = (width as usize).saturating_sub(hints_width(keys));
    let shown = window(&texts, marked, avail);
    let entries = list[shown.start..shown.end]
        .iter()
        .zip(&texts[shown.start..shown.end])
        .map(|(subject, text)| BarEntry {
            text: shown.cut.clone().unwrap_or_else(|| text.clone()),
            status: subject.status,
            attached: subject.handle() == *attached,
        })
        .collect();
    let hidden = |show: bool, count: usize| (show && count > 0).then_some(count);
    SessionBar {
        handle: attached.clone(),
        keys,
        left: hidden(shown.show_left, shown.start),
        entries,
        right: hidden(shown.show_right, list.len() - shown.end),
        next,
        previous,
    }
}

/// The first bar of a session that was just created (contracts/host-chain.md §3): the hints and
/// its own entry, Starting. The full bar comes at the next attach or poll.
pub fn first_bar(handle: Handle, name: &str, keys: HostKeys) -> SessionBar {
    let subject = BarSubject {
        attachment: Attachment::Unassigned(handle.clone()),
        name: name.to_string(),
        project: String::new(),
        status: SessionStatus::Starting,
    };
    session_bar(
        std::slice::from_ref(&subject),
        &handle,
        keys,
        UNBOUNDED,
        None,
        None,
    )
}

/// The bars to write for the current model while the client is on `attached`, `width` cells wide:
/// one for every member of the switch cycle and one for the attached session, each with its own
/// switch targets (plan P-A7).
pub fn bars(app: &App, attached: &Handle, width: u16) -> Vec<SessionBar> {
    let keys = app.settings.key_bindings.host_keys();
    let list = bar_list(app);
    let stopping: BTreeSet<SessionId> = app.stopping.keys().copied().collect();
    let unassigned_stops: BTreeSet<Handle> = app.unassigned_stops.keys().cloned().collect();
    let cycle = switch_cycle(&list, &stopping, &unassigned_stops);
    let mut members: Vec<Handle> = list
        .iter()
        .map(BarSubject::handle)
        .filter(|handle| handle == attached || cycle.contains(handle))
        .collect();
    // A host session that the model does not list yet still gets the bar it is attached with.
    if !members.contains(attached) {
        members.push(attached.clone());
    }
    members
        .into_iter()
        .map(|handle| {
            let next = next(&list, &cycle, &handle);
            let previous = previous(&list, &cycle, &handle);
            session_bar(&list, &handle, keys, width, next, previous)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::main_session::MainSession;
    use crate::projects::ProjectList;
    use crate::session_host::bar::render;
    use crate::sessions::ToolId;
    use crate::ui::testing::{sessions, unassigned_rows};
    use crate::ui::theme::{ColorDepth, Theme};
    use SessionStatus::{Exited, Idle, Starting, Waiting, Working};

    /// A client width that holds every entry of the small bars below.
    const WIDE: u16 = 200;

    fn app_over(paths: &[&str]) -> App {
        let list = paths.iter().fold(ProjectList::default(), |list, path| {
            list.with_added(path, true).unwrap()
        });
        App::with_projects(Vec::new(), list)
    }

    fn main_session(status: SessionStatus) -> MainSession {
        MainSession {
            tool: ToolId::ClaudeCode,
            status,
            status_since: None,
            created_at: 0,
        }
    }

    fn names(list: &[BarSubject]) -> Vec<&str> {
        list.iter().map(|subject| subject.name.as_str()).collect()
    }

    #[test]
    fn the_list_is_main_then_projects_then_unassigned() {
        let mut app = app_over(&["/a/one", "/a/two"]);
        app.main = Some(main_session(Idle));
        app.sessions = sessions(&[
            (1, 2, "second", Working),
            (2, 1, "first", Waiting),
            (3, 1, "done", Exited),
        ]);
        app.unassigned = unassigned_rows(&[("old-run", 4, false)]);
        let list = bar_list(&app);
        assert_eq!(names(&list), ["Main", "first", "done", "second", "old-run"]);
        assert_eq!(list[0].handle(), Handle::main());
        assert_eq!(list[1].handle(), Handle::of(crate::sessions::SessionId(2)));
        assert_eq!(list[4].handle(), Handle::listed("old-run"));
        let statuses: Vec<_> = list.iter().map(|subject| subject.status).collect();
        assert_eq!(statuses, [Idle, Waiting, Exited, Working, Working]);
    }

    #[test]
    fn folding_does_not_hide_a_session() {
        let mut app = app_over(&["/a/one"]);
        app.projects.projects[0].folded = true;
        app.sessions = sessions(&[(1, 1, "kept", Working)]);
        assert_eq!(names(&bar_list(&app)), ["kept"]);
    }

    #[test]
    fn no_main_session_is_no_main_entry() {
        let mut app = app_over(&["/a/one"]);
        app.sessions = sessions(&[(1, 1, "alpha", Working)]);
        assert_eq!(names(&bar_list(&app)), ["alpha"]);
    }

    #[test]
    fn an_entry_reads_glyph_name_status() {
        let subject = |status| BarSubject {
            attachment: Attachment::Unassigned(Handle::listed("x")),
            name: "api".to_string(),
            project: "web".to_string(),
            status,
        };
        let texts: Vec<String> = [Starting, Working, Waiting, Idle, Exited]
            .into_iter()
            .map(|status| entry_text(&subject(status), false))
            .collect();
        assert_eq!(
            texts,
            [
                "◌ api Starting",
                "● api Working",
                "◆ api Waiting",
                "◇ api Idle",
                "○ api Exited"
            ]
        );
        assert_eq!(entry_text(&subject(Idle), true), "◇ api Idle · web");
    }

    #[test]
    fn a_shared_name_gets_its_project() {
        let mut app = app_over(&["/a/one", "/a/two"]);
        app.main = Some(main_session(Working));
        app.sessions = sessions(&[
            (1, 1, "fix", Working),
            (2, 2, "fix", Waiting),
            (3, 2, "Main", Idle),
            (4, 2, "solo", Idle),
        ]);
        app.unassigned = unassigned_rows(&[("fix", 4, false)]);
        let texts = with_suffixes(&bar_list(&app));
        assert_eq!(
            texts,
            [
                "● Main Working · oxherd",
                "● fix Working · one",
                "◆ fix Waiting · two",
                "◇ Main Idle · two",
                "◇ solo Idle",
                "● fix Working · Unassigned",
            ]
        );
    }

    #[test]
    fn an_unassigned_name_shows_without_control_characters() {
        let mut app = app_over(&[]);
        app.unassigned = unassigned_rows(&[("a\u{1b}[2Jb", 4, false)]);
        assert_eq!(names(&bar_list(&app)), ["a?[2Jb"]);
    }

    #[test]
    fn the_bar_holds_hints_and_every_entry_with_the_attached_one_marked() {
        let mut app = app_over(&["/a/one"]);
        app.sessions = sessions(&[
            (1, 1, "one", Working),
            (2, 1, "two", Waiting),
            (3, 1, "three", Starting),
        ]);
        let attached = Handle::of(crate::sessions::SessionId(2));
        let bars = bars(&app, &attached, WIDE);
        // One bar for each of the three sessions, which all are in the cycle.
        assert_eq!(bars.len(), 3);
        let bar = bars.iter().find(|bar| bar.handle == attached).unwrap();
        assert_eq!((bar.left, bar.right), (None, None));
        let marked: Vec<_> = bar.entries.iter().map(|entry| entry.attached).collect();
        assert_eq!(marked, [false, true, false]);
        assert_eq!(
            render(bar, Theme::Dark, ColorDepth::Mono),
            "Ctrl+] Detach  Alt+, Prev  Alt+. Next  ● one Working  [◆ two Waiting]  \
             ◌ three Starting"
        );
    }

    #[test]
    fn the_hints_follow_the_saved_keys() {
        let mut app = app_over(&["/a/one"]);
        app.sessions = sessions(&[(1, 1, "one", Working)]);
        let mut keys = app.settings.key_bindings;
        keys.keys[crate::ui::keys::Action::Detach.index()] =
            crate::ui::keys::Keys::one(crate::ui::keys::Key::parse("F10").unwrap());
        app.settings.key_bindings = keys;
        let bars = bars(&app, &Handle::of(crate::sessions::SessionId(1)), WIDE);
        assert_eq!(bars.len(), 1);
        assert!(
            render(&bars[0], Theme::Dark, ColorDepth::Mono).starts_with("F10 Detach  Alt+, Prev")
        );
    }

    #[test]
    fn a_new_session_starts_with_the_hints_and_its_own_entry() {
        let keys = crate::ui::keys::KeyBindings::default().host_keys();
        let bar = first_bar(Handle::of(crate::sessions::SessionId(5)), "fix-login", keys);
        assert_eq!(bar.handle, Handle::of(crate::sessions::SessionId(5)));
        assert_eq!(
            render(&bar, Theme::Dark, ColorDepth::Mono),
            "Ctrl+] Detach  Alt+, Prev  Alt+. Next  [◌ fix-login Starting]"
        );
    }

    #[test]
    fn a_status_change_changes_the_bar() {
        let mut app = app_over(&["/a/one"]);
        app.sessions = sessions(&[(1, 1, "one", Working)]);
        let attached = Handle::of(crate::sessions::SessionId(1));
        let before = bars(&app, &attached, WIDE);
        assert_eq!(before, bars(&app, &attached, WIDE));
        app.sessions = sessions(&[(1, 1, "one", Waiting)]);
        assert_ne!(before, bars(&app, &attached, WIDE));
    }
    fn handles(names: &[&str]) -> Vec<Handle> {
        names.iter().map(|name| Handle::listed(name)).collect()
    }

    fn id(id: u64) -> crate::sessions::SessionId {
        crate::sessions::SessionId(id)
    }

    #[test]
    fn the_cycle_passes_over_exited_stopping_and_idle_unassigned_sessions() {
        let mut app = app_over(&["/a/one"]);
        app.main = Some(main_session(Exited));
        app.sessions = sessions(&[
            (1, 1, "run", Working),
            (2, 1, "done", Exited),
            (3, 1, "going", Working),
            (4, 1, "wait", Waiting),
        ]);
        app.unassigned = unassigned_rows(&[("live", 5, false), ("gone", 6, true)]);
        let list = bar_list(&app);
        let stopping = BTreeSet::from([id(3)]);
        let cycle = switch_cycle(&list, &stopping, &BTreeSet::new());
        assert_eq!(
            cycle,
            [Handle::of(id(1)), Handle::of(id(4)), Handle::listed("live")]
        );
        let stopped = BTreeSet::from([Handle::listed("live")]);
        let cycle = switch_cycle(&list, &BTreeSet::new(), &stopped);
        assert_eq!(
            cycle,
            [Handle::of(id(1)), Handle::of(id(3)), Handle::of(id(4))]
        );
    }

    #[test]
    fn an_unassigned_session_that_is_not_working_is_not_in_the_cycle() {
        let mut app = app_over(&[]);
        app.unassigned = unassigned_rows(&[("a", 1, false), ("b", 2, false)]);
        let mut list = bar_list(&app);
        list[1].status = Idle;
        let cycle = switch_cycle(&list, &BTreeSet::new(), &BTreeSet::new());
        assert_eq!(cycle, handles(&["a"]));
    }

    #[test]
    fn main_is_in_the_cycle_unless_it_is_exited() {
        let mut app = app_over(&["/a/one"]);
        app.sessions = sessions(&[(1, 1, "one", Working)]);
        app.main = Some(main_session(Idle));
        let list = bar_list(&app);
        let cycle = switch_cycle(&list, &BTreeSet::new(), &BTreeSet::new());
        assert_eq!(cycle, [Handle::main(), Handle::of(id(1))]);
        app.main = Some(main_session(Exited));
        let list = bar_list(&app);
        let cycle = switch_cycle(&list, &BTreeSet::new(), &BTreeSet::new());
        assert_eq!(cycle, [Handle::of(id(1))]);
    }

    fn three_over(statuses: [SessionStatus; 3]) -> (Vec<BarSubject>, Vec<Handle>) {
        let mut app = app_over(&["/a/one"]);
        app.sessions = sessions(&[
            (1, 1, "a", statuses[0]),
            (2, 1, "b", statuses[1]),
            (3, 1, "c", statuses[2]),
        ]);
        let list = bar_list(&app);
        let cycle = switch_cycle(&list, &BTreeSet::new(), &BTreeSet::new());
        (list, cycle)
    }

    #[test]
    fn next_and_previous_move_along_the_bar_and_wrap() {
        let (list, cycle) = three_over([Working, Working, Working]);
        let at = |n| Handle::of(id(n));
        assert_eq!(next(&list, &cycle, &at(1)), Some(at(2)));
        assert_eq!(next(&list, &cycle, &at(3)), Some(at(1)));
        assert_eq!(previous(&list, &cycle, &at(2)), Some(at(1)));
        assert_eq!(previous(&list, &cycle, &at(1)), Some(at(3)));
    }

    #[test]
    fn next_and_previous_pass_over_what_is_not_in_the_cycle() {
        let (list, cycle) = three_over([Working, Exited, Working]);
        let at = |n| Handle::of(id(n));
        assert_eq!(next(&list, &cycle, &at(1)), Some(at(3)));
        assert_eq!(previous(&list, &cycle, &at(3)), Some(at(1)));
        // The attached session may itself be out of the cycle (it ended while attached).
        assert_eq!(next(&list, &cycle, &at(2)), Some(at(3)));
        assert_eq!(previous(&list, &cycle, &at(2)), Some(at(1)));
    }

    #[test]
    fn no_other_member_gives_no_target() {
        let (list, cycle) = three_over([Working, Exited, Exited]);
        let one = Handle::of(id(1));
        assert_eq!(
            (next(&list, &cycle, &one), previous(&list, &cycle, &one)),
            (None, None)
        );
        let (list, cycle) = three_over([Exited, Exited, Exited]);
        assert_eq!(next(&list, &cycle, &one), None);
        let alone = bar_list(&app_over(&[]));
        assert_eq!(next(&alone, &[], &one), None);
    }

    #[test]
    fn each_bar_holds_its_own_targets() {
        let mut app = app_over(&["/a/one"]);
        app.sessions = sessions(&[
            (1, 1, "a", Working),
            (2, 1, "b", Exited),
            (3, 1, "c", Working),
        ]);
        let bars = bars(&app, &Handle::of(id(1)), WIDE);
        // Cycle members a and c: the Exited b has no bar and no table.
        let handles: Vec<_> = bars.iter().map(|bar| bar.handle.clone()).collect();
        assert_eq!(handles, [Handle::of(id(1)), Handle::of(id(3))]);
        assert_eq!(bars[0].next, Some(Handle::of(id(3))));
        assert_eq!(bars[0].previous, Some(Handle::of(id(3))));
        assert_eq!(bars[1].next, Some(Handle::of(id(1))));
    }

    /// An app whose one project holds `s1` to `s{count}`, all Working.
    fn crowded(count: u64) -> App {
        let names: Vec<String> = (1..=count).map(|n| format!("s{n}")).collect();
        let mut app = app_over(&["/a/one"]);
        let rows: Vec<_> = names
            .iter()
            .zip(1..)
            .map(|(name, n)| (n, 1, name.as_str(), Working))
            .collect();
        app.sessions = sessions(&rows);
        app
    }

    /// The cells the bar takes at Rgb, where the attached pill pads the entry by two cells.
    fn drawn_width(bar: &SessionBar) -> usize {
        let text = render(bar, Theme::Dark, ColorDepth::Mono);
        // Mono is one cell narrower than the pill form in the hints.
        Span::raw(text.replace("##", "#")).width() + 1
    }

    #[test]
    fn the_hints_are_forty_cells_at_the_default_keys() {
        let keys = crate::ui::keys::KeyBindings::default().host_keys();
        assert_eq!(hints_width(keys), 40);
    }

    #[test]
    fn twenty_sessions_keep_the_attached_one_and_the_counts_add_up() {
        let app = crowded(20);
        for attached in [1, 2, 10, 11, 19, 20] {
            let handle = Handle::of(id(attached));
            for width in 40..=200u16 {
                let bars = bars(&app, &handle, width);
                let bar = bars.iter().find(|bar| bar.handle == handle).unwrap();
                let marked: Vec<_> = bar.entries.iter().filter(|entry| entry.attached).collect();
                assert_eq!(marked.len(), 1, "attached {attached} at {width}");
                let shown = bar.entries.len();
                assert!(shown >= 1);
                assert_ne!(bar.left, Some(0));
                assert_ne!(bar.right, Some(0));
                // Below 52 cells the room cannot hold the entry and both counts.
                if width >= 52 {
                    assert_eq!(
                        bar.left.unwrap_or(0) + shown + bar.right.unwrap_or(0),
                        20,
                        "attached {attached} at {width}"
                    );
                    assert!(
                        drawn_width(bar) <= width as usize,
                        "attached {attached} at {width}: {}",
                        render(bar, Theme::Dark, ColorDepth::Mono)
                    );
                }
            }
        }
    }

    #[test]
    fn a_wide_bar_shows_every_entry_and_no_counts() {
        let app = crowded(20);
        let handle = Handle::of(id(7));
        // 20 entries of 12 cells, 19 separators of 2, the 2 cells of the attached one, the hints.
        // s1 to s9 take 12 cells and s10 to s20 take 13.
        let width = 40 + 9 * 12 + 11 * 13 + 19 * 2 + 2;
        let bars = bars(&app, &handle, width as u16);
        let bar = bars.iter().find(|bar| bar.handle == handle).unwrap();
        assert_eq!((bar.left, bar.entries.len(), bar.right), (None, 20, None));
        let bars = super::bars(&app, &handle, width as u16 - 1);
        let bar = bars.iter().find(|bar| bar.handle == handle).unwrap();
        assert!(bar.entries.len() < 20);
    }

    #[test]
    fn the_counts_sit_on_the_side_that_is_hidden() {
        let app = crowded(20);
        let at = |n: u64, width: u16| {
            let handle = Handle::of(id(n));
            bars(&app, &handle, width)
                .into_iter()
                .find(|bar| bar.handle == handle)
                .unwrap()
        };
        // 80 cells: 40 for the hints, so two 12-cell entries and the counts fit.
        let first = at(1, 80);
        assert_eq!(first.left, None);
        assert_eq!(first.right, Some(20 - first.entries.len()));
        assert!(first.entries[0].attached);
        let last = at(20, 80);
        assert_eq!(last.right, None);
        assert_eq!(last.left, Some(20 - last.entries.len()));
        assert!(last.entries.last().unwrap().attached);
        let middle = at(10, 80);
        assert!(middle.left.is_some() && middle.right.is_some());
        let rendered = render(&last, Theme::Dark, ColorDepth::Mono);
        assert!(rendered.contains("Next  <"), "{rendered}");
        assert!(rendered.ends_with("[● s20 Working]"), "{rendered}");
    }

    #[test]
    fn a_neighbour_is_added_only_with_the_counts_it_leaves() {
        let texts: Vec<String> = ["aaaa", "bbbb", "cccc", "dddd", "eeee"]
            .iter()
            .map(|text| text.to_string())
            .collect();
        // Attached `cccc` is 6 cells. Run of 3: 6 + 4 + 2 + 4 + 2 = 18 and two counts of 3 = 24.
        let run = window(&texts, Some(2), 24);
        assert_eq!((run.start, run.end), (1, 4));
        assert!(run.show_left && run.show_right && run.cut.is_none());
        // One cell less and the right neighbour does not fit with the counts.
        let run = window(&texts, Some(2), 23);
        assert_eq!((run.start, run.end), (2, 5));
        assert!(run.show_left && !run.show_right);
        // The whole list fits without counts at 4*5 + 4*2 + 2 = 30.
        let run = window(&texts, Some(2), 30);
        assert_eq!((run.start, run.end), (0, 5));
        assert!(!run.show_left && !run.show_right);
    }

    #[test]
    fn a_single_entry_that_does_not_fit_is_cut_with_an_ellipsis() {
        let long = "● a-very-long-session-name-that-cannot-fit Working".to_string();
        let texts = vec!["● a Idle".to_string(), long, "● z Idle".to_string()];
        let run = window(&texts, Some(1), 20);
        assert_eq!((run.start, run.end), (1, 2));
        let cut = run.cut.expect("the entry is cut");
        assert!(cut.ends_with('…'));
        // The text, the two cells of its pill and both counts (`<1 ` and ` 1>`) fill the room.
        assert!(run.show_left && run.show_right);
        assert_eq!(Span::raw(cut.as_str()).width() + 2 + 3 + 3, 20);
    }

    #[test]
    fn with_no_room_for_the_counts_the_cut_entry_stands_alone() {
        let long = "● a-very-long-session-name-that-cannot-fit Working".to_string();
        let texts = vec!["● a Idle".to_string(), long, "● z Idle".to_string()];
        let run = window(&texts, Some(1), 8);
        assert!(!run.show_left && !run.show_right);
        let cut = run.cut.expect("the entry is cut");
        assert!(cut.ends_with('…'));
        assert_eq!(Span::raw(cut.as_str()).width() + 2, 8);
        // Nothing is left of the room: the entry is the ellipsis alone.
        let run = window(&texts, Some(1), 0);
        assert_eq!(run.cut.as_deref(), Some("…"));
    }

    #[test]
    fn a_bar_that_is_cut_stays_one_entry_long() {
        let mut app = app_over(&["/a/one"]);
        let name = "n".repeat(60);
        app.sessions = sessions(&[(1, 1, name.as_str(), Working), (2, 1, "other", Working)]);
        let handle = Handle::of(id(1));
        let bars = bars(&app, &handle, 60);
        let bar = bars.iter().find(|bar| bar.handle == handle).unwrap();
        assert_eq!(bar.entries.len(), 1);
        assert!(bar.entries[0].text.ends_with('…'));
        assert!(bar.entries[0].attached);
    }

    #[test]
    fn a_session_the_list_does_not_hold_gets_the_first_entries() {
        let app = crowded(20);
        let bars = bars(&app, &Handle::listed("outside"), 80);
        let bar = bars
            .iter()
            .find(|bar| bar.handle == Handle::listed("outside"));
        let bar = bar.unwrap();
        assert!(bar.entries.iter().all(|entry| !entry.attached));
        assert_eq!(bar.left, None);
        assert!(bar.right.is_some());
    }

    #[test]
    fn an_attached_session_outside_the_cycle_still_has_a_bar() {
        let mut app = app_over(&["/a/one"]);
        app.sessions = sessions(&[(1, 1, "a", Exited), (2, 1, "b", Working)]);
        let bars = bars(&app, &Handle::of(id(1)), WIDE);
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0].handle, Handle::of(id(1)));
        assert_eq!(bars[0].next, Some(Handle::of(id(2))));
    }
}
