//! Mouse input for the main screen: event classification and list hit geometry.

use std::time::Duration;

use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

use super::{ListRow, Selected};

/// Two left presses on the same row at most this far apart make a double-click (spec A-2); the
/// limit itself counts.
pub const DOUBLE_CLICK: Duration = Duration::from_millis(500);

/// How many rows one wheel notch scrolls the list (spec A-2).
pub const WHEEL_STEP: usize = 3;

/// What the last draw put in the list area (data-model.md `DrawnList`). `render` writes it and
/// `App::handle_mouse` reads it, so a press is matched to what the user saw.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DrawnList {
    /// Frame row of the first list line.
    pub top: u16,
    /// Rows of the list area: the scroll window.
    pub height: u16,
    /// One per drawn line, top to bottom; at most `height`.
    pub lines: Vec<DrawnLine>,
}

/// One line of the drawn list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawnLine {
    /// A header, a session, the Unassigned header, or an Unassigned session.
    Row(ListRow),
    /// A preview line under the selected session; content, not a row.
    Preview,
}

/// The first press of a possible double-click (data-model.md `ClickPair`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClickPair {
    /// The row pressed, by identity, so a redraw between two presses does no harm.
    pub target: Selected,
    /// `services.timer.now()` at that press.
    pub at: Duration,
}

/// What one mouse event means to the main screen. Modifiers are ignored (FR-001).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseIntent {
    /// The left button went down on this frame row.
    LeftPress { row: u16 },
    /// The right or middle button went down.
    OtherPress,
    /// One vertical wheel notch.
    Wheel { down: bool },
    /// Release, drag, move, and horizontal wheel: nothing to do (FR-005).
    Inert,
}

/// Classifies `event`.
pub fn intent(event: &MouseEvent) -> MouseIntent {
    match event.kind {
        MouseEventKind::Down(MouseButton::Left) => MouseIntent::LeftPress { row: event.row },
        MouseEventKind::Down(MouseButton::Right | MouseButton::Middle) => MouseIntent::OtherPress,
        MouseEventKind::ScrollDown => MouseIntent::Wheel { down: true },
        MouseEventKind::ScrollUp => MouseIntent::Wheel { down: false },
        MouseEventKind::Up(_)
        | MouseEventKind::Drag(_)
        | MouseEventKind::Moved
        | MouseEventKind::ScrollLeft
        | MouseEventKind::ScrollRight => MouseIntent::Inert,
    }
}

/// The line drawn at frame `row`, if any. The column does not matter: every column of a drawn line
/// hits it. Only `top <= row < top + lines.len()` hits.
pub fn hit(list: &DrawnList, row: u16) -> Option<&DrawnLine> {
    let index = usize::from(row.checked_sub(list.top)?);
    list.lines.get(index)
}

/// What one wheel notch does to the list (data-model.md §6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scrolled {
    /// The new index of the first drawn row.
    pub offset: usize,
    /// The row to select, when the selected row left the window; `None` leaves the selection.
    pub select: Option<Selected>,
}

/// One wheel notch over the `rows` of a list drawn in a window of `height` rows, from `offset`
/// with `selected` selected. `None` when nothing changes: the list fits, or it is already at that
/// edge. The window moves by [`WHEEL_STEP`] rows, kept inside the list. A selected row that falls
/// outside the new window is replaced by the nearest selectable row inside it, so the selection
/// stays in view; the Unassigned header is never chosen (research MS-08).
pub fn scroll(
    offset: usize,
    selected: Option<&Selected>,
    rows: &[ListRow],
    height: usize,
    down: bool,
) -> Option<Scrolled> {
    let last = rows.len().checked_sub(height)?;
    let next = if down {
        (offset + WHEEL_STEP).min(last)
    } else {
        offset.saturating_sub(WHEEL_STEP)
    };
    if next == offset {
        return None;
    }
    let window = next..next + height;
    let index = selected.and_then(|selected| {
        rows.iter()
            .position(|row| row.selection().as_ref() == Some(selected))
    });
    let select = index
        .filter(|index| !window.contains(index))
        .and_then(|index| {
            let mut in_view = rows[window.clone()].iter();
            if index < next {
                in_view.find_map(ListRow::selection)
            } else {
                in_view.rev().find_map(ListRow::selection)
            }
        });
    Some(Scrolled {
        offset: next,
        select,
    })
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

    use super::*;
    use crate::projects::ProjectId;
    use crate::sessions::SessionId;

    fn event(kind: MouseEventKind, modifiers: KeyModifiers) -> MouseEvent {
        MouseEvent {
            kind,
            column: 7,
            row: 4,
            modifiers,
        }
    }

    const EVERY_MODIFIER: [KeyModifiers; 5] = [
        KeyModifiers::NONE,
        KeyModifiers::SHIFT,
        KeyModifiers::CONTROL,
        KeyModifiers::ALT,
        KeyModifiers::SHIFT
            .union(KeyModifiers::CONTROL)
            .union(KeyModifiers::ALT),
    ];

    #[test]
    fn every_kind_maps_to_its_intent_whatever_the_modifiers() {
        let table = [
            (
                MouseEventKind::Down(MouseButton::Left),
                MouseIntent::LeftPress { row: 4 },
            ),
            (
                MouseEventKind::Down(MouseButton::Right),
                MouseIntent::OtherPress,
            ),
            (
                MouseEventKind::Down(MouseButton::Middle),
                MouseIntent::OtherPress,
            ),
            (
                MouseEventKind::ScrollDown,
                MouseIntent::Wheel { down: true },
            ),
            (MouseEventKind::ScrollUp, MouseIntent::Wheel { down: false }),
            (MouseEventKind::Up(MouseButton::Left), MouseIntent::Inert),
            (MouseEventKind::Up(MouseButton::Right), MouseIntent::Inert),
            (MouseEventKind::Up(MouseButton::Middle), MouseIntent::Inert),
            (MouseEventKind::Drag(MouseButton::Left), MouseIntent::Inert),
            (MouseEventKind::Drag(MouseButton::Right), MouseIntent::Inert),
            (
                MouseEventKind::Drag(MouseButton::Middle),
                MouseIntent::Inert,
            ),
            (MouseEventKind::Moved, MouseIntent::Inert),
            (MouseEventKind::ScrollLeft, MouseIntent::Inert),
            (MouseEventKind::ScrollRight, MouseIntent::Inert),
        ];
        for (kind, expected) in table {
            for modifiers in EVERY_MODIFIER {
                assert_eq!(
                    intent(&event(kind, modifiers)),
                    expected,
                    "{kind:?} with {modifiers:?}"
                );
            }
        }
    }

    #[test]
    fn a_left_press_carries_its_row_and_ignores_the_column() {
        for (column, row) in [(0, 0), (79, 23), (500, 65_535)] {
            let press = MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            };
            assert_eq!(intent(&press), MouseIntent::LeftPress { row });
        }
    }

    fn drawn(top: u16, height: u16, lines: Vec<DrawnLine>) -> DrawnList {
        DrawnList { top, height, lines }
    }

    fn rows() -> Vec<DrawnLine> {
        vec![
            DrawnLine::Row(ListRow::Project(ProjectId(1))),
            DrawnLine::Row(ListRow::Session(SessionId(1))),
            DrawnLine::Preview,
            DrawnLine::Row(ListRow::UnassignedHeader),
        ]
    }

    #[test]
    fn a_row_above_the_list_hits_nothing() {
        let list = drawn(2, 10, rows());
        assert_eq!(hit(&list, 0), None);
        assert_eq!(hit(&list, 1), None);
    }

    #[test]
    fn a_row_inside_the_list_hits_the_line_drawn_there() {
        let list = drawn(2, 10, rows());
        assert_eq!(
            hit(&list, 2),
            Some(&DrawnLine::Row(ListRow::Project(ProjectId(1))))
        );
        assert_eq!(
            hit(&list, 3),
            Some(&DrawnLine::Row(ListRow::Session(SessionId(1))))
        );
    }

    #[test]
    fn a_row_below_the_last_line_hits_nothing_even_inside_the_list_area() {
        let list = drawn(2, 10, rows());
        assert_eq!(hit(&list, 6), None);
        assert_eq!(hit(&list, 11), None);
        assert_eq!(hit(&list, u16::MAX), None);
    }

    #[test]
    fn a_preview_line_and_the_unassigned_header_are_hit_as_what_they_are() {
        let list = drawn(2, 10, rows());
        assert_eq!(hit(&list, 4), Some(&DrawnLine::Preview));
        assert_eq!(
            hit(&list, 5),
            Some(&DrawnLine::Row(ListRow::UnassignedHeader))
        );
    }

    #[test]
    fn the_first_and_last_drawn_lines_are_the_edges() {
        let list = drawn(0, 4, rows());
        assert!(hit(&list, 0).is_some());
        assert!(hit(&list, 3).is_some());
        assert_eq!(hit(&list, 4), None);
    }

    #[test]
    fn an_empty_list_has_nothing_to_hit() {
        for list in [
            DrawnList::default(),
            drawn(3, 0, Vec::new()),
            drawn(3, 5, Vec::new()),
        ] {
            for row in [0, 3, 4, 100] {
                assert_eq!(hit(&list, row), None, "{list:?} row {row}");
            }
        }
    }

    #[test]
    fn a_list_at_the_end_of_the_row_range_does_not_overflow() {
        let list = drawn(u16::MAX - 1, 2, rows());
        assert_eq!(
            hit(&list, u16::MAX - 1),
            Some(&DrawnLine::Row(ListRow::Project(ProjectId(1))))
        );
        assert!(hit(&list, u16::MAX).is_some());
    }

    #[test]
    fn the_constants_are_the_spec_values() {
        assert_eq!(DOUBLE_CLICK, std::time::Duration::from_millis(500));
        assert_eq!(WHEEL_STEP, 3);
    }

    /// `n` session rows, each its own selectable row (display index = id).
    fn sessions(n: u64) -> Vec<ListRow> {
        (0..n).map(|id| ListRow::Session(SessionId(id))).collect()
    }

    fn session(id: u64) -> Selected {
        Selected::Session(SessionId(id))
    }

    #[test]
    fn a_list_that_fits_does_not_scroll() {
        let rows = sessions(5);
        for height in [5, 6, 50] {
            assert_eq!(scroll(0, Some(&session(2)), &rows, height, true), None);
            assert_eq!(scroll(0, Some(&session(2)), &rows, height, false), None);
        }
        assert_eq!(scroll(0, None, &[], 0, true), None);
    }

    #[test]
    fn a_list_at_an_edge_does_not_scroll_further() {
        let rows = sessions(25);
        assert_eq!(scroll(0, Some(&session(0)), &rows, 10, false), None);
        assert_eq!(scroll(15, Some(&session(24)), &rows, 10, true), None);
    }

    #[test]
    fn a_notch_moves_the_window_by_three_rows() {
        let rows = sessions(25);
        let down = scroll(0, Some(&session(5)), &rows, 10, true).expect("scrolls");
        assert_eq!(down.offset, 3);
        assert_eq!(down.select, None, "row 5 is still inside [3, 13)");
        let up = scroll(6, Some(&session(8)), &rows, 10, false).expect("scrolls");
        assert_eq!(up.offset, 3);
        assert_eq!(up.select, None, "row 8 is still inside [3, 13)");
    }

    #[test]
    fn a_notch_near_an_edge_is_clamped_to_it() {
        let rows = sessions(25);
        let down = scroll(13, Some(&session(20)), &rows, 10, true).expect("scrolls");
        assert_eq!(down.offset, 15, "n - h = 15, not 16");
        let up = scroll(2, Some(&session(5)), &rows, 10, false).expect("scrolls");
        assert_eq!(up.offset, 0);
    }

    #[test]
    fn a_selection_scrolled_out_above_moves_to_the_first_row_in_view() {
        let rows = sessions(25);
        let down = scroll(0, Some(&session(1)), &rows, 10, true).expect("scrolls");
        assert_eq!(down.offset, 3);
        assert_eq!(down.select, Some(session(3)));
    }

    #[test]
    fn a_selection_scrolled_out_below_moves_to_the_last_row_in_view() {
        let rows = sessions(25);
        let up = scroll(10, Some(&session(19)), &rows, 10, false).expect("scrolls");
        assert_eq!(up.offset, 7);
        assert_eq!(up.select, Some(session(16)), "the window is [7, 17)");
    }

    #[test]
    fn the_unassigned_header_is_never_selected() {
        let mut rows = sessions(4);
        rows.push(ListRow::UnassignedHeader);
        rows.extend((10..16).map(|id| ListRow::Session(SessionId(id))));
        // 11 rows, window of 4: down from 0 shows [3, 7) and the header is index 4.
        let down = scroll(0, Some(&session(0)), &rows, 4, true).expect("scrolls");
        assert_eq!(down.offset, 3);
        assert_eq!(down.select, Some(session(3)));
        // Window [4, 8) starts at the header: the first selectable row at or after it is index 5.
        let at_header = scroll(1, Some(&session(0)), &rows, 4, true).expect("scrolls");
        assert_eq!(at_header.offset, 4);
        assert_eq!(at_header.select, Some(session(10)));
        // Window [0, 4) ends before the header at index 4: the last selectable row is index 3.
        let up = scroll(3, Some(&session(10)), &rows, 4, false).expect("scrolls");
        assert_eq!(up.offset, 0);
        assert_eq!(up.select, Some(session(3)));
    }

    #[test]
    fn a_missing_selection_stays_missing() {
        let rows = sessions(25);
        let down = scroll(0, None, &rows, 10, true).expect("scrolls");
        assert_eq!(down.offset, 3);
        assert_eq!(down.select, None);
    }

    #[test]
    fn a_selection_that_is_not_listed_stays_as_it_is() {
        let rows = sessions(25);
        let down = scroll(0, Some(&session(99)), &rows, 10, true).expect("scrolls");
        assert_eq!(down.select, None);
    }

    /// SC-002: whatever notches come, the selected row stays in the window.
    #[test]
    fn selection_stays_in_view_for_every_notch_sequence() {
        let mut rows = sessions(12);
        rows.push(ListRow::UnassignedHeader);
        rows.extend((100..112).map(|id| ListRow::Session(SessionId(id))));
        let height = 7;
        for start in [0, 9, 17] {
            for length in 0..=12u32 {
                for bits in 0..(1u32 << length) {
                    let mut offset = start.min(rows.len() - height);
                    let mut selected = rows
                        .get(offset + 1)
                        .and_then(ListRow::selection)
                        .expect("a selectable row in view");
                    for step in 0..length {
                        let down = bits >> step & 1 == 1;
                        if let Some(next) = scroll(offset, Some(&selected), &rows, height, down) {
                            offset = next.offset;
                            if let Some(select) = next.select {
                                selected = select;
                            }
                        }
                        let index = rows
                            .iter()
                            .position(|row| row.selection().as_ref() == Some(&selected))
                            .expect("the selection is a listed row");
                        assert!(
                            (offset..offset + height).contains(&index),
                            "start {start} bits {bits:b} step {step}: row {index} outside \
                             [{offset}, {})",
                            offset + height
                        );
                    }
                }
            }
        }
    }
}
