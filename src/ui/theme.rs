//! The two themes, how a draw is painted with one, and how "system" is resolved (research ST-01,
//! ST-03, ST-07; contracts/theme.md). `render` draws plain text; [`paint`] then gives every cell
//! one of the four pairs of the active [`Palette`], so no cell holds a color outside the set.

use std::ffi::OsString;
use std::fmt::Debug;
use std::ops::Range;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use crate::settings::ThemeChoice;

/// The resolved theme the manager draws with. Never saved.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Theme {
    Light,
    #[default]
    Dark,
}

/// What the terminal reports about its own background.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Brightness {
    Light,
    Dark,
}

/// One foreground and background, both indexed colors of 16 to 255.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pair {
    pub fg: Color,
    pub bg: Color,
}

impl Pair {
    const fn indexed(fg: u8, bg: u8) -> Self {
        Self {
            fg: Color::Indexed(fg),
            bg: Color::Indexed(bg),
        }
    }

    /// The WCAG contrast ratio of the pair.
    pub fn contrast(self) -> f64 {
        match (self.fg, self.bg) {
            (Color::Indexed(fg), Color::Indexed(bg)) => contrast(fg, bg),
            _ => 1.0,
        }
    }

    fn style(self) -> Style {
        // Reset first, so no modifier a cell already holds survives (contracts/theme.md T3).
        Style::reset().fg(self.fg).bg(self.bg)
    }
}

/// The four roles a draw is painted with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// All text.
    pub base: Pair,
    /// The selected row of the list and the selected Settings item.
    pub selected: Pair,
    /// The key summary row.
    pub summary: Pair,
    /// The notice rows.
    pub notice: Pair,
}

impl Palette {
    /// The four pairs, in role order.
    pub fn pairs(self) -> [Pair; 4] {
        [self.base, self.selected, self.summary, self.notice]
    }
}

impl Theme {
    /// The fixed palette of the theme (contracts/theme.md §1).
    pub fn palette(self) -> Palette {
        match self {
            Self::Dark => Palette {
                base: Pair::indexed(252, 234),
                selected: Pair::indexed(255, 238),
                summary: Pair::indexed(234, 250),
                notice: Pair::indexed(217, 234),
            },
            Self::Light => Palette {
                base: Pair::indexed(235, 255),
                selected: Pair::indexed(232, 252),
                summary: Pair::indexed(255, 238),
                notice: Pair::indexed(88, 255),
            },
        }
    }
}

/// Which rows of a draw take a role other than `base`. Rows are absolute in the frame; rebuilt
/// every draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaintPlan {
    /// The selected list row or the selected Settings item.
    pub selected_row: Option<u16>,
    /// The rows of the notice area.
    pub notice_rows: Range<u16>,
    /// The key summary row. `None` only for the enlarge message, which paints no summary.
    pub summary_row: Option<u16>,
}

/// Paints `area` of `buffer`: `base` on every cell, then `notice`, `selected`, and `summary` on
/// the rows of `plan`. Styles only; no symbol changes (contracts/theme.md §2).
pub fn paint(buffer: &mut Buffer, area: Rect, plan: &PaintPlan, palette: Palette) {
    buffer.set_style(area, palette.base.style());
    for row in plan.notice_rows.clone() {
        buffer.set_style(row_of(area, row), palette.notice.style());
    }
    if let Some(row) = plan.selected_row {
        buffer.set_style(row_of(area, row), palette.selected.style());
    }
    if let Some(row) = plan.summary_row {
        buffer.set_style(row_of(area, row), palette.summary.style());
    }
}

/// The cells of `area` in row `y`; empty when the row is outside `area`.
fn row_of(area: Rect, y: u16) -> Rect {
    Rect::new(area.x, y, area.width, 1).intersection(area)
}

/// The WCAG 2.x contrast ratio of two xterm-256 indices of 16 to 255.
pub fn contrast(fg: u8, bg: u8) -> f64 {
    let (a, b) = (luminance(fg), luminance(bg));
    let (light, dark) = if a >= b { (a, b) } else { (b, a) };
    (light + 0.05) / (dark + 0.05)
}

/// The RGB of an xterm-256 index of 16 to 255: the 6×6×6 cube, then the grayscale ramp.
fn rgb(index: u8) -> [u8; 3] {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    if index >= 232 {
        let gray = 8 + 10 * (index - 232);
        return [gray; 3];
    }
    let cube = usize::from(index.saturating_sub(16));
    let level = |step: usize| LEVELS.get(step % 6).copied().unwrap_or(0);
    [level(cube / 36), level(cube / 6), level(cube)]
}

/// The relative luminance of an xterm-256 index.
fn luminance(index: u8) -> f64 {
    let [r, g, b] = rgb(index).map(|channel| {
        let value = f64::from(channel) / 255.0;
        if value <= 0.03928 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Where the terminal's preference comes from: the only way "system" is resolved.
pub trait ThemeSignal: Debug {
    /// What the terminal reports, or `None` when it reports nothing clear.
    fn read(&self) -> Option<Brightness>;
}

/// The `COLORFGBG` variable of the launch environment (research ST-03).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorFgBg {
    pub value: Option<OsString>,
}

impl ThemeSignal for ColorFgBg {
    fn read(&self) -> Option<Brightness> {
        let text = self.value.as_ref()?.to_str()?;
        let color: u8 = text.rsplit(';').next()?.parse().ok()?;
        match color {
            0..=6 | 8 => Some(Brightness::Dark),
            7 | 9..=15 => Some(Brightness::Light),
            _ => None,
        }
    }
}

/// The theme to draw with for the chosen `choice`. `signal` is read only for `System`, and an
/// unclear answer resolves to dark (contracts/theme.md §4).
pub fn resolve(choice: ThemeChoice, signal: &dyn ThemeSignal) -> Theme {
    match choice {
        ThemeChoice::Light => Theme::Light,
        ThemeChoice::Dark => Theme::Dark,
        ThemeChoice::System => match signal.read() {
            Some(Brightness::Light) => Theme::Light,
            Some(Brightness::Dark) | None => Theme::Dark,
        },
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use ratatui::style::Modifier;

    use super::*;

    const THEMES: [Theme; 2] = [Theme::Light, Theme::Dark];

    fn index(color: Color) -> u8 {
        match color {
            Color::Indexed(n) => n,
            other => panic!("not an indexed color: {other:?}"),
        }
    }

    #[derive(Debug)]
    struct Fixed(Cell<Option<Brightness>>, Cell<usize>);

    impl ThemeSignal for Fixed {
        fn read(&self) -> Option<Brightness> {
            self.1.set(self.1.get() + 1);
            self.0.get()
        }
    }

    fn colorfgbg(value: &str) -> Option<Brightness> {
        ColorFgBg {
            value: Some(value.into()),
        }
        .read()
    }

    #[test]
    fn every_pair_meets_4_5_to_1() {
        for theme in THEMES {
            for pair in theme.palette().pairs() {
                let ratio = contrast(index(pair.fg), index(pair.bg));
                assert!(ratio >= 4.5, "{theme:?} {pair:?}: {ratio}");
                assert!((pair.contrast() - ratio).abs() < f64::EPSILON);
            }
        }
    }

    #[test]
    fn contrast_matches_known_values() {
        // Black on white is the WCAG maximum; xterm 16 is black, 231 is white.
        assert!((contrast(16, 231) - 21.0).abs() < 0.01);
        assert!((contrast(231, 231) - 1.0).abs() < f64::EPSILON);
        // The values of contracts/theme.md §1, to two places.
        assert!((contrast(252, 234) - 11.05).abs() < 0.01);
        assert!((contrast(88, 255) - 8.92).abs() < 0.01);
    }

    #[test]
    fn palette_uses_only_indexed_16_to_255() {
        for theme in THEMES {
            for pair in theme.palette().pairs() {
                for color in [pair.fg, pair.bg] {
                    assert!(matches!(color, Color::Indexed(16..=255)), "{color:?}");
                }
            }
        }
    }

    #[test]
    fn theme_sets_no_text_modifier() {
        for theme in THEMES {
            let palette = theme.palette();
            let area = Rect::new(0, 0, 6, 4);
            let mut buffer = Buffer::empty(area);
            buffer.set_style(
                area,
                Style::new().add_modifier(Modifier::BOLD | Modifier::REVERSED),
            );
            let plan = PaintPlan {
                selected_row: Some(1),
                notice_rows: 2..3,
                summary_row: Some(3),
            };
            paint(&mut buffer, area, &plan, palette);
            assert!(buffer.content().iter().all(|cell| cell.modifier.is_empty()));
        }
    }

    #[test]
    fn paint_gives_each_row_its_role_and_keeps_symbols() {
        let palette = Theme::Dark.palette();
        let area = Rect::new(0, 0, 4, 5);
        let mut buffer = Buffer::filled(area, ratatui::buffer::Cell::new("x"));
        let plan = PaintPlan {
            selected_row: Some(1),
            notice_rows: 2..4,
            summary_row: Some(4),
        };
        paint(&mut buffer, area, &plan, palette);
        let expected = [
            palette.base,
            palette.selected,
            palette.notice,
            palette.notice,
            palette.summary,
        ];
        for (y, pair) in (0_u16..).zip(expected) {
            for x in 0..area.width {
                let cell = &buffer[(x, y)];
                assert_eq!((cell.fg, cell.bg), (pair.fg, pair.bg), "({x}, {y})");
                assert_eq!(cell.symbol(), "x");
            }
        }
    }

    #[test]
    fn no_summary_row_paints_no_summary_role() {
        let palette = Theme::Dark.palette();
        let area = Rect::new(0, 0, 4, 3);
        let mut buffer = Buffer::empty(area);
        let plan = PaintPlan {
            selected_row: None,
            notice_rows: 0..0,
            summary_row: None,
        };
        paint(&mut buffer, area, &plan, palette);
        for cell in buffer.content() {
            assert_eq!((cell.fg, cell.bg), (palette.base.fg, palette.base.bg));
            assert_ne!((cell.fg, cell.bg), (palette.summary.fg, palette.summary.bg));
        }
    }

    #[test]
    fn paint_ignores_rows_outside_the_area() {
        let palette = Theme::Light.palette();
        let area = Rect::new(0, 0, 3, 2);
        let mut buffer = Buffer::empty(area);
        let plan = PaintPlan {
            selected_row: Some(9),
            notice_rows: 5..8,
            summary_row: Some(1),
        };
        paint(&mut buffer, area, &plan, palette);
        assert_eq!(buffer[(0, 0)].bg, palette.base.bg);
        assert_eq!(buffer[(0, 1)].bg, palette.summary.bg);
    }

    #[test]
    fn colorfgbg_table() {
        assert_eq!(colorfgbg("15;0"), Some(Brightness::Dark));
        assert_eq!(colorfgbg("0;15"), Some(Brightness::Light));
        assert_eq!(colorfgbg("12;default;0"), Some(Brightness::Dark));
        assert_eq!(colorfgbg("0;7"), Some(Brightness::Light));
        assert_eq!(colorfgbg("0;8"), Some(Brightness::Dark));
        assert_eq!(colorfgbg("0;6"), Some(Brightness::Dark));
        assert_eq!(colorfgbg("0;9"), Some(Brightness::Light));
        assert_eq!(colorfgbg("default"), None);
        assert_eq!(colorfgbg("0;default"), None);
        assert_eq!(colorfgbg(""), None);
        assert_eq!(colorfgbg("abc"), None);
        assert_eq!(colorfgbg("0;16"), None);
        assert_eq!(colorfgbg("0;-1"), None);
        assert_eq!(colorfgbg("0;999"), None);
        assert_eq!(ColorFgBg { value: None }.read(), None);
    }

    #[cfg(unix)]
    #[test]
    fn colorfgbg_non_utf8_is_none() {
        use std::os::unix::ffi::OsStringExt;
        let signal = ColorFgBg {
            value: Some(OsString::from_vec(vec![b'0', b';', 0xff])),
        };
        assert_eq!(signal.read(), None);
    }

    #[test]
    fn resolve_table() {
        let cases = [
            (ThemeChoice::Light, None, Theme::Light, 0),
            (ThemeChoice::Dark, Some(Brightness::Light), Theme::Dark, 0),
            (
                ThemeChoice::System,
                Some(Brightness::Light),
                Theme::Light,
                1,
            ),
            (ThemeChoice::System, Some(Brightness::Dark), Theme::Dark, 1),
            (ThemeChoice::System, None, Theme::Dark, 1),
        ];
        for (choice, answer, expected, reads) in cases {
            let signal = Fixed(Cell::new(answer), Cell::new(0));
            assert_eq!(resolve(choice, &signal), expected, "{choice:?} {answer:?}");
            assert_eq!(signal.1.get(), reads, "{choice:?} {answer:?}");
        }
    }
}
