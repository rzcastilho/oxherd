//! The two themes, how a draw is painted with one, and how "system" is resolved (research ST-01,
//! ST-03, ST-07; contracts/theme.md). `render` draws plain text; [`paint`] then gives every cell
//! one of the four pairs of the active [`Palette`], so no cell holds a color outside the set.

use std::ffi::OsString;
use std::fmt::Debug;
use std::ops::Range;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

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

/// A color role of the modern palette (contracts/theme-roles.md §1). Thirteen, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Background,
    Surface,
    AltSurface,
    Border,
    FocusedBorder,
    Text,
    Muted,
    Accent,
    AltAccent,
    Success,
    Warning,
    Danger,
    Info,
}

impl Role {
    /// Every role, in declaration order.
    pub const ALL: [Role; 13] = [
        Role::Background,
        Role::Surface,
        Role::AltSurface,
        Role::Border,
        Role::FocusedBorder,
        Role::Text,
        Role::Muted,
        Role::Accent,
        Role::AltAccent,
        Role::Success,
        Role::Warning,
        Role::Danger,
        Role::Info,
    ];

    /// The position of the role in [`Role::ALL`].
    fn slot(self) -> usize {
        self as usize
    }
}

/// Text decoration of a span. Decoration only: every fact a cell shows is also in its text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Attrs {
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
}

impl Attrs {
    /// No decoration.
    pub const NONE: Attrs = Attrs {
        bold: false,
        dim: false,
        italic: false,
    };
    /// Bold only.
    pub const BOLD: Attrs = Attrs {
        bold: true,
        dim: false,
        italic: false,
    };
    /// Dim only.
    pub const DIM: Attrs = Attrs {
        bold: false,
        dim: true,
        italic: false,
    };

    fn modifier(self) -> Modifier {
        let mut modifier = Modifier::empty();
        if self.bold {
            modifier |= Modifier::BOLD;
        }
        if self.dim {
            modifier |= Modifier::DIM;
        }
        if self.italic {
            modifier |= Modifier::ITALIC;
        }
        modifier
    }
}

/// How many colors the terminal draws, chosen once at launch (contracts/theme-roles.md §2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ColorDepth {
    /// `Color::Rgb`.
    Rgb,
    /// `Color::Indexed` of 16 to 255.
    Indexed256,
    /// The four 014 gray pairs, no modifiers.
    #[default]
    Mono,
}

impl ColorDepth {
    /// The depth for the launch environment `env`: a non-empty `NO_COLOR` is `Mono`; else
    /// `COLORTERM` of `truecolor` or `24bit` (ASCII case ignored) is `Rgb`; else `Indexed256`.
    pub(crate) fn detect(env: &[(OsString, OsString)]) -> Self {
        let get = |name: &str| {
            env.iter()
                .find(|(key, _)| key.as_os_str() == name)
                .map(|(_, value)| value)
        };
        if get("NO_COLOR").is_some_and(|value| !value.is_empty()) {
            return Self::Mono;
        }
        let truecolor = get("COLORTERM")
            .and_then(|value| value.to_str())
            .is_some_and(|value| {
                value.eq_ignore_ascii_case("truecolor") || value.eq_ignore_ascii_case("24bit")
            });
        if truecolor {
            Self::Rgb
        } else {
            Self::Indexed256
        }
    }
}

/// The RGB of each role of a theme, indexed by [`Role::ALL`] (contracts/theme-roles.md §1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RolePalette {
    pub rgb: [[u8; 3]; 13],
}

const fn hex(value: u32) -> [u8; 3] {
    [(value >> 16) as u8, (value >> 8) as u8, value as u8]
}

impl Theme {
    /// The fixed role colors of the theme.
    pub fn roles(self) -> RolePalette {
        let values: [u32; 13] = match self {
            Self::Dark => [
                0x14161F, 0x262A3D, 0x1D2030, 0x7A82AA, 0x8AA4FF, 0xE4E7F2, 0xA3AAC6, 0xB79CFF,
                0x6FD3F2, 0x8FDB8A, 0xF2C46B, 0xFF7F96, 0x82AFFF,
            ],
            Self::Light => [
                0xFAFAFC, 0xE6E8F2, 0xEFF0F6, 0x7C8296, 0x3E5FD6, 0x1E2130, 0x4E5468, 0x5528C2,
                0x00728F, 0x17672B, 0x8A5600, 0xAE1C38, 0x2453C8,
            ],
        };
        RolePalette {
            rgb: values.map(hex),
        }
    }
}

/// The squared RGB distance of two colors.
fn distance(a: [u8; 3], b: [u8; 3]) -> u32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| u32::from(x.abs_diff(y)).pow(2))
        .sum()
}

/// The xterm-256 index of 16 to 255 nearest to `target`: smallest squared RGB distance, a tie
/// going to the lower index.
pub fn nearest(target: [u8; 3]) -> u8 {
    (16..=255_u8)
        .min_by_key(|&index| (distance(rgb(index), target), index))
        .unwrap_or(16)
}

/// The theme's role colors at one depth, built when the theme changes, never per draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedPalette {
    pub theme: Theme,
    pub depth: ColorDepth,
    colors: [Color; 13],
    /// The 014 palette, used at [`ColorDepth::Mono`].
    pub mono: Palette,
}

impl Default for ResolvedPalette {
    /// The dark theme at `Mono`: what a test `App` draws with.
    fn default() -> Self {
        Self::new(Theme::Dark, ColorDepth::Mono)
    }
}

impl ResolvedPalette {
    /// The palette of `theme` at `depth`.
    pub fn new(theme: Theme, depth: ColorDepth) -> Self {
        let roles = theme.roles();
        let colors = roles.rgb.map(|[r, g, b]| match depth {
            ColorDepth::Rgb => Color::Rgb(r, g, b),
            ColorDepth::Indexed256 | ColorDepth::Mono => Color::Indexed(nearest([r, g, b])),
        });
        Self {
            theme,
            depth,
            colors,
            mono: theme.palette(),
        }
    }

    /// The color of `role` at this depth.
    pub fn color(&self, role: Role) -> Color {
        self.colors[role.slot()]
    }
}

/// A run of cells of one row that takes roles (contracts/theme-roles.md §4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyledSpan {
    pub row: u16,
    /// Absolute frame columns, clipped to the painted area.
    pub cols: Range<u16>,
    /// `None` keeps what the cell holds.
    pub fg: Option<Role>,
    pub bg: Option<Role>,
    pub attrs: Attrs,
}

/// Which rows of a draw take a role other than the base, and which spans take roles. Rows are
/// absolute in the frame; rebuilt every draw.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PaintPlan {
    /// The selected list row or the selected Settings item.
    pub selected_row: Option<u16>,
    /// The rows of the notice area.
    pub notice_rows: Range<u16>,
    /// The key summary row. `None` only for the enlarge message, which paints no summary.
    pub summary_row: Option<u16>,
    /// Spans applied in order, last wins. Ignored at [`ColorDepth::Mono`].
    pub spans: Vec<StyledSpan>,
    /// The cells the selection paints, when they are not the whole of `selected_row`: the content
    /// of one pane, or the two rows of a card. Takes the place of `selected_row` for painting.
    pub selected_area: Option<Rect>,
}

/// Paints `area` of `buffer`. At `Mono`: `base` on every cell, then `notice`, `selected`, and
/// `summary` on the rows of `plan`. Otherwise: `Text` on `Background`, `Surface` on the selected,
/// summary and notice rows, then the spans. Styles only; no symbol changes.
pub fn paint(buffer: &mut Buffer, area: Rect, plan: &PaintPlan, palette: &ResolvedPalette) {
    if palette.depth == ColorDepth::Mono {
        let mono = palette.mono;
        buffer.set_style(area, mono.base.style());
        for row in plan.notice_rows.clone() {
            buffer.set_style(row_of(area, row), mono.notice.style());
        }
        if let Some(selected) = plan.selected_area {
            buffer.set_style(selected.intersection(area), mono.selected.style());
        } else if let Some(row) = plan.selected_row {
            buffer.set_style(row_of(area, row), mono.selected.style());
        }
        if let Some(row) = plan.summary_row {
            buffer.set_style(row_of(area, row), mono.summary.style());
        }
        return;
    }
    let color = |role| palette.color(role);
    buffer.set_style(
        area,
        Style::reset()
            .fg(color(Role::Text))
            .bg(color(Role::Background)),
    );
    let surface = Style::new().bg(color(Role::Surface));
    for row in plan.notice_rows.clone() {
        buffer.set_style(row_of(area, row), surface);
    }
    if let Some(selected) = plan.selected_area {
        buffer.set_style(selected.intersection(area), surface);
    } else if let Some(row) = plan.selected_row {
        buffer.set_style(row_of(area, row), surface);
    }
    if let Some(row) = plan.summary_row {
        buffer.set_style(row_of(area, row), surface);
    }
    for span in &plan.spans {
        let width = span.cols.end.saturating_sub(span.cols.start);
        let cells = Rect::new(span.cols.start, span.row, width, 1).intersection(area);
        let mut style = Style::new().add_modifier(span.attrs.modifier());
        if let Some(role) = span.fg {
            style = style.fg(color(role));
        }
        if let Some(role) = span.bg {
            style = style.bg(color(role));
        }
        buffer.set_style(cells, style);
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
pub(crate) fn rgb(index: u8) -> [u8; 3] {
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
    luminance_rgb(rgb(index))
}

/// The WCAG 2.x contrast ratio of two RGB colors.
pub fn contrast_rgb(fg: [u8; 3], bg: [u8; 3]) -> f64 {
    let (a, b) = (luminance_rgb(fg), luminance_rgb(bg));
    let (light, dark) = if a >= b { (a, b) } else { (b, a) };
    (light + 0.05) / (dark + 0.05)
}

/// The RGB of the cell color `color`: a true color as is, an index through the xterm-256 table;
/// `None` for the sixteen named colors and `Reset`.
pub fn rgb_of(color: Color) -> Option<[u8; 3]> {
    match color {
        Color::Rgb(r, g, b) => Some([r, g, b]),
        Color::Indexed(n @ 16..=255) => Some(rgb(n)),
        _ => None,
    }
}

/// The relative luminance of an RGB color.
fn luminance_rgb(color: [u8; 3]) -> f64 {
    let [r, g, b] = color.map(|channel| {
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
                ..PaintPlan::default()
            };
            paint(
                &mut buffer,
                area,
                &plan,
                &ResolvedPalette::new(theme, ColorDepth::Mono),
            );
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
            ..PaintPlan::default()
        };
        paint(
            &mut buffer,
            area,
            &plan,
            &ResolvedPalette::new(Theme::Dark, ColorDepth::Mono),
        );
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
            ..PaintPlan::default()
        };
        paint(
            &mut buffer,
            area,
            &plan,
            &ResolvedPalette::new(Theme::Dark, ColorDepth::Mono),
        );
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
            ..PaintPlan::default()
        };
        paint(
            &mut buffer,
            area,
            &plan,
            &ResolvedPalette::new(Theme::Light, ColorDepth::Mono),
        );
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

    // ---- feature 020: roles, depth, painting ----

    fn env(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect()
    }

    const TEXT_ROLES: [Role; 8] = [
        Role::Text,
        Role::Muted,
        Role::Accent,
        Role::AltAccent,
        Role::Success,
        Role::Warning,
        Role::Danger,
        Role::Info,
    ];
    const BACKGROUNDS: [Role; 3] = [Role::Background, Role::Surface, Role::AltSurface];
    const BORDERS: [Role; 3] = [Role::Border, Role::FocusedBorder, Role::Danger];

    fn ratio(palette: &ResolvedPalette, fg: Role, bg: Role) -> f64 {
        let rgb = |role| rgb_of(palette.color(role)).expect("a role is a true or indexed color");
        contrast_rgb(rgb(fg), rgb(bg))
    }

    #[test]
    fn role_table_matches_the_contract() {
        // (role, dark rgb, dark 256, light rgb, light 256) of contracts/theme-roles.md §1.
        let table: [(Role, u32, u8, u32, u8); 13] = [
            (Role::Background, 0x14161F, 234, 0xFAFAFC, 231),
            (Role::Surface, 0x262A3D, 236, 0xE6E8F2, 255),
            (Role::AltSurface, 0x1D2030, 235, 0xEFF0F6, 255),
            (Role::Border, 0x7A82AA, 103, 0x7C8296, 102),
            (Role::FocusedBorder, 0x8AA4FF, 111, 0x3E5FD6, 62),
            (Role::Text, 0xE4E7F2, 255, 0x1E2130, 235),
            (Role::Muted, 0xA3AAC6, 146, 0x4E5468, 240),
            (Role::Accent, 0xB79CFF, 147, 0x5528C2, 55),
            (Role::AltAccent, 0x6FD3F2, 81, 0x00728F, 24),
            (Role::Success, 0x8FDB8A, 114, 0x17672B, 22),
            (Role::Warning, 0xF2C46B, 221, 0x8A5600, 94),
            (Role::Danger, 0xFF7F96, 210, 0xAE1C38, 125),
            (Role::Info, 0x82AFFF, 111, 0x2453C8, 26),
        ];
        assert_eq!(table.map(|row| row.0), Role::ALL);
        for (theme, pick) in [(Theme::Dark, 0), (Theme::Light, 1)] {
            let rgb_palette = ResolvedPalette::new(theme, ColorDepth::Rgb);
            let index_palette = ResolvedPalette::new(theme, ColorDepth::Indexed256);
            for (role, dark_rgb, dark_256, light_rgb, light_256) in table {
                let (value, index) = if pick == 0 {
                    (dark_rgb, dark_256)
                } else {
                    (light_rgb, light_256)
                };
                let [r, g, b] = hex(value);
                assert_eq!(
                    rgb_palette.color(role),
                    Color::Rgb(r, g, b),
                    "{theme:?} {role:?}"
                );
                assert_eq!(
                    index_palette.color(role),
                    Color::Indexed(index),
                    "{theme:?} {role:?}"
                );
            }
        }
    }

    #[test]
    fn contrast_holds_at_rgb_and_256() {
        for theme in THEMES {
            for depth in [ColorDepth::Rgb, ColorDepth::Indexed256] {
                let palette = ResolvedPalette::new(theme, depth);
                for bg in BACKGROUNDS {
                    for fg in TEXT_ROLES {
                        let got = ratio(&palette, fg, bg);
                        assert!(got >= 4.5, "C1 {theme:?} {depth:?} {fg:?} on {bg:?}: {got}");
                    }
                    for fg in BORDERS {
                        let got = ratio(&palette, fg, bg);
                        assert!(got >= 3.0, "C3 {theme:?} {depth:?} {fg:?} on {bg:?}: {got}");
                    }
                }
                let got = ratio(&palette, Role::Background, Role::Accent);
                assert!(got >= 4.5, "C2 {theme:?} {depth:?}: {got}");
            }
        }
    }

    #[test]
    fn indexed_colors_are_nearest_in_16_to_255() {
        for theme in THEMES {
            let palette = ResolvedPalette::new(theme, ColorDepth::Indexed256);
            for (role, rgb_value) in Role::ALL.into_iter().zip(theme.roles().rgb) {
                let Color::Indexed(n) = palette.color(role) else {
                    panic!("{role:?} is not indexed");
                };
                assert!((16..=255).contains(&n));
                assert_eq!(n, nearest(rgb_value));
            }
        }
    }

    #[test]
    fn nearest_tie_goes_to_the_lower_index() {
        // Every ramp gray and cube color is exact for itself.
        assert_eq!(nearest(rgb(16)), 16);
        assert_eq!(nearest(rgb(231)), 231);
        // 255 (0xEE) and the cube's 255 level (index 231, 0xFF) are 17 apart; the midpoint of two
        // adjacent ramp grays is a tie between them: (8+10k + 8+10(k+1)) / 2 = 13 + 10k.
        let midpoint = [133, 133, 133];
        let (low, high) = (nearest(midpoint), nearest(midpoint));
        assert_eq!(low, high);
        let candidates: Vec<u8> = (16..=255_u8)
            .filter(|&i| distance(rgb(i), midpoint) == distance(rgb(low), midpoint))
            .collect();
        assert_eq!(Some(&low), candidates.iter().min());
    }

    #[test]
    fn colors_outside_16_to_255_appear_only_as_rgb() {
        for theme in THEMES {
            for depth in [ColorDepth::Indexed256, ColorDepth::Mono] {
                let palette = ResolvedPalette::new(theme, depth);
                for role in Role::ALL {
                    assert!(
                        matches!(palette.color(role), Color::Indexed(16..=255)),
                        "{theme:?} {depth:?} {role:?}"
                    );
                }
            }
            let palette = ResolvedPalette::new(theme, ColorDepth::Rgb);
            assert!(
                Role::ALL
                    .into_iter()
                    .all(|role| matches!(palette.color(role), Color::Rgb(..)))
            );
        }
    }

    #[test]
    fn spans_set_only_bold_dim_italic_and_never_at_mono() {
        let area = Rect::new(0, 0, 8, 2);
        let plan = PaintPlan {
            spans: vec![
                StyledSpan {
                    row: 0,
                    cols: 0..3,
                    fg: Some(Role::Danger),
                    bg: None,
                    attrs: Attrs {
                        bold: true,
                        dim: true,
                        italic: true,
                    },
                },
                StyledSpan {
                    row: 1,
                    cols: 2..40,
                    fg: Some(Role::Muted),
                    bg: Some(Role::Accent),
                    attrs: Attrs::DIM,
                },
            ],
            ..PaintPlan::default()
        };
        let allowed = Modifier::BOLD | Modifier::DIM | Modifier::ITALIC;
        for theme in THEMES {
            for depth in [ColorDepth::Rgb, ColorDepth::Indexed256] {
                let palette = ResolvedPalette::new(theme, depth);
                let mut buffer = Buffer::empty(area);
                paint(&mut buffer, area, &plan, &palette);
                assert!(
                    buffer
                        .content()
                        .iter()
                        .all(|c| allowed.contains(c.modifier))
                );
                assert_eq!(buffer[(0, 0)].fg, palette.color(Role::Danger));
                assert_eq!(buffer[(0, 0)].bg, palette.color(Role::Background));
                assert!(buffer[(0, 0)].modifier.contains(Modifier::BOLD));
                assert!(buffer[(3, 0)].modifier.is_empty());
                assert_eq!(buffer[(7, 1)].bg, palette.color(Role::Accent));
            }
            let palette = ResolvedPalette::new(theme, ColorDepth::Mono);
            let mut buffer = Buffer::empty(area);
            paint(&mut buffer, area, &plan, &palette);
            assert!(buffer.content().iter().all(|c| c.modifier.is_empty()));
            assert!(
                buffer
                    .content()
                    .iter()
                    .all(|c| (c.fg, c.bg) == (palette.mono.base.fg, palette.mono.base.bg))
            );
        }
    }

    #[test]
    fn rows_take_surface_and_summary_keeps_its_cells() {
        let area = Rect::new(0, 0, 4, 4);
        let plan = PaintPlan {
            selected_row: Some(1),
            notice_rows: 2..3,
            summary_row: Some(3),
            ..PaintPlan::default()
        };
        let palette = ResolvedPalette::new(Theme::Dark, ColorDepth::Rgb);
        let mut buffer = Buffer::filled(area, ratatui::buffer::Cell::new("x"));
        paint(&mut buffer, area, &plan, &palette);
        let bgs: Vec<Color> = (0..4).map(|y| buffer[(0, y)].bg).collect();
        let (base, surface) = (
            palette.color(Role::Background),
            palette.color(Role::Surface),
        );
        assert_eq!(bgs, [base, surface, surface, surface]);
        assert!(buffer.content().iter().all(|c| c.symbol() == "x"));
    }

    #[test]
    fn detect_table() {
        let cases: [(&[(&str, &str)], ColorDepth); 9] = [
            (&[], ColorDepth::Indexed256),
            (&[("COLORTERM", "truecolor")], ColorDepth::Rgb),
            (&[("COLORTERM", "24bit")], ColorDepth::Rgb),
            (&[("COLORTERM", "TrueColor")], ColorDepth::Rgb),
            (&[("COLORTERM", "24BIT")], ColorDepth::Rgb),
            (&[("COLORTERM", "yes")], ColorDepth::Indexed256),
            (&[("NO_COLOR", "1")], ColorDepth::Mono),
            (
                &[("NO_COLOR", "1"), ("COLORTERM", "truecolor")],
                ColorDepth::Mono,
            ),
            (
                &[("NO_COLOR", ""), ("COLORTERM", "truecolor")],
                ColorDepth::Rgb,
            ),
        ];
        for (pairs, expected) in cases {
            assert_eq!(ColorDepth::detect(&env(pairs)), expected, "{pairs:?}");
        }
        assert_eq!(
            ColorDepth::detect(&env(&[("NO_COLOR", "")])),
            ColorDepth::Indexed256
        );
    }

    #[cfg(unix)]
    #[test]
    fn detect_handles_non_utf8_values() {
        use std::os::unix::ffi::OsStringExt;
        let bad = OsString::from_vec(vec![0xff, 0xfe]);
        let truecolor_bad = vec![("COLORTERM".into(), bad.clone())];
        assert_eq!(ColorDepth::detect(&truecolor_bad), ColorDepth::Indexed256);
        let no_color_bad = vec![
            ("NO_COLOR".into(), bad),
            ("COLORTERM".into(), "truecolor".into()),
        ];
        assert_eq!(ColorDepth::detect(&no_color_bad), ColorDepth::Mono);
    }
}
