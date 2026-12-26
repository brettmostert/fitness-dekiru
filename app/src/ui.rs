//! Small shared pieces: colours, buttons, cards and headings.

use rune::tok::{self, Theme, radius, type_};
use rune::{Color, El, TextStyle, col, el, row, text};

pub const HERO: TextStyle = TextStyle::new(28.0, 700.0);
pub const H2: TextStyle = TextStyle::new(17.0, 650.0);
pub const TIMER: TextStyle = TextStyle::new(88.0, 700.0);
/// The clock beside the name, under a large video.
pub const TIMER_S: TextStyle = TextStyle::new(52.0, 700.0);
/// The clock when there is no video: as large as the column allows.
pub const TIMER_XL: TextStyle = TextStyle::new(120.0, 700.0);
pub const BIG: TextStyle = TextStyle::new(22.0, 650.0);
/// Numbers in a phone's tile strip.
pub const MID: TextStyle = TextStyle::new(18.0, 650.0);

/// A small word under an indicator (the mic button's state).
pub const CAPTION: TextStyle = TextStyle::new(11.0, 500.0);

/// Below this content width, small icon buttons drop their words and keep the tooltip.
pub const COMPACT_BELOW: f32 = 980.0;

/// Below this window width the layout is a phone's: a bottom bar, rows that stack, no keyboard
/// hints.
pub const PHONE_BELOW: f32 = 700.0;

/// Below this window width (and above a phone's) the sidebar shows only its icons, a rail.
pub const RAIL_BELOW: f32 = 900.0;

/// The smallest thing to tap on a phone (Android asks for 48 dp).
pub const TOUCH: f32 = 48.0;

thread_local! {
    static COMPACT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static PHONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static DARK: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    static INSETS: std::cell::Cell<([f32; 4], f32)> = const { std::cell::Cell::new(([0.0; 4], 0.0)) };
}

/// Set once per frame: the system bars' insets (`[top, right, bottom, left]`, from Android's
/// status and gesture bars; none on the desktop) and the soft keyboard's height.
pub fn set_insets(safe: [f32; 4], keyboard: f32) {
    INSETS.with(|c| c.set((safe, keyboard)));
}

/// The system bars' insets, `[top, right, bottom, left]`.
pub fn safe() -> [f32; 4] {
    INSETS.with(|c| c.get().0)
}

/// How far the soft keyboard reaches up from the bottom, 0 when it is closed.
pub fn keyboard() -> f32 {
    INSETS.with(|c| c.get().1)
}

/// What the bottom of the screen loses: the gesture bar, or the keyboard when it is open.
pub fn bottom_inset() -> f32 {
    safe()[2].max(keyboard())
}

/// Light, dark, or as the system is: pref `theme`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Appearance {
    System,
    Dark,
    Light,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Dark, Appearance::Light];
    pub fn key(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Dark => "dark",
            Appearance::Light => "light",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => "Match system",
            Appearance::Dark => "Dark",
            Appearance::Light => "Light",
        }
    }
    /// From the pref, or `DEKIRU_THEME` (for snapshots).
    pub fn load(store: &dekiru_store::Store) -> Appearance {
        let key = std::env::var("DEKIRU_THEME").ok().or_else(|| store.pref("theme"));
        Appearance::ALL.into_iter().find(|a| Some(a.key()) == key.as_deref()).unwrap_or(Appearance::System)
    }
    /// For the system's chrome around the app.
    pub fn scheme(self) -> rune::ColorScheme {
        match self {
            Appearance::System => rune::ColorScheme::System,
            Appearance::Dark => rune::ColorScheme::Dark,
            Appearance::Light => rune::ColorScheme::Light,
        }
    }

    pub fn dark(self, system_dark: bool) -> bool {
        match self {
            Appearance::System => system_dark,
            Appearance::Dark => true,
            Appearance::Light => false,
        }
    }
}

/// Set once per frame, before anything takes a colour.
pub fn set_dark(dark: bool) {
    DARK.with(|c| c.set(dark));
}

pub fn dark() -> bool {
    DARK.with(|c| c.get())
}

/// A colour made to read as text or a mark: as it is on dark, deepened on light so it keeps its
/// contrast against white.
pub fn ink(c: Color) -> Color {
    if dark() {
        return c;
    }
    let [l, a, b, alpha] = c.to_oklab();
    Color::from_oklab_mapped([l.min(0.55), a, b, alpha])
}

/// Set once per frame: compact from the content's width, phone from the window's (the window,
/// so that hiding the sidebar on a phone can't flip the layout back).
pub fn set_layout(window: f32, content: f32) {
    COMPACT.with(|c| c.set(content < COMPACT_BELOW || window < PHONE_BELOW));
    PHONE.with(|c| c.set(window < PHONE_BELOW));
}

/// The padding around a screen's content.
pub fn page_pad() -> f32 {
    if phone() { 16.0 } else { 32.0 }
}

pub fn compact() -> bool {
    COMPACT.with(|c| c.get())
}

/// Laid out as on a phone.
pub fn phone() -> bool {
    PHONE.with(|c| c.get())
}

/// The fill of a tag or day that is not picked: grey on dark, a pale track on light.
pub fn tag_off(alpha: f32) -> Color {
    if dark() { theme().control_off.alpha(alpha) } else { theme().control_track }
}

pub fn theme() -> Theme {
    tok::theme(dark())
}

pub fn accent() -> Color {
    tok::accent(0, dark())
}

pub fn good() -> Color {
    ink(Color::srgb(0x4CC778))
}

/// Sets (repeated groups of steps): violet, apart from exercise blue, warm-up orange and
/// cool-down green.
pub fn set_color() -> Color {
    ink(Color::srgb(0xB18CFF))
}

pub fn warn() -> Color {
    ink(Color::srgb(0xFAA838))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Plain,
    Quiet,
    /// Deletes something: red.
    Danger,
}

pub fn danger() -> Color {
    ink(Color::srgb(0xE5484D))
}

/// A button. `key` must be unique among its siblings.
pub fn button(key: impl Into<String>, label: impl Into<String>, kind: Kind) -> El {
    let t = theme();
    let label = label.into();
    let (fill, fg) = match kind {
        Kind::Primary => (accent(), Color::WHITE),
        Kind::Plain => (t.card, t.text),
        Kind::Quiet => (Color::TRANSPARENT, t.text_secondary),
        Kind::Danger => (danger(), Color::WHITE),
    };
    let mut b = row()
        .key(key.into())
        .role("button")
        .label(label.clone())
        .focusable(true)
        .h(36.0)
        .px(16.0)
        .center()
        .radius(radius::MD)
        .fill(fill)
        .hover(t.hover)
        .press(t.press)
        .child(text(label).font(type_::TITLE).color(fg));
    if kind == Kind::Plain {
        b = b.border(1.0, t.card_border);
    }
    b
}

/// A large touch-friendly button for the player.
pub fn big_button(key: impl Into<String>, label: impl Into<String>, kind: Kind) -> El {
    button(key, label, kind).h(56.0).px(28.0).min_w(140.0)
}

pub fn card() -> El {
    let t = theme();
    col().padding(16.0).gap(8.0).radius(radius::LG).fill(t.card).border(1.0, t.card_border)
}

pub fn heading(s: impl Into<String>) -> El {
    text(s.into()).font(HERO).color(theme().text)
}

pub fn h2(s: impl Into<String>) -> El {
    text(s.into()).font(H2).color(theme().text)
}

pub fn body(s: impl Into<String>) -> El {
    text(s.into()).font(type_::BODY).color(theme().text).wrap()
}

pub fn muted(s: impl Into<String>) -> El {
    text(s.into()).font(type_::BODY).color(theme().text_secondary).wrap()
}

pub fn label(s: impl Into<String>) -> El {
    text(s.into()).font(type_::LABEL).color(theme().text_secondary)
}

/// A small rounded tag.
pub fn chip(s: impl Into<String>, color: Color) -> El {
    el().px(8.0).h(20.0).center().radius(10.0).fill(color.alpha(0.18)).child(text(s.into()).font(type_::LABEL).color(ink(color)))
}

/// A table column: its title and a fixed width, or `None` to take the space left.
pub type Column = (&'static str, Option<f32>);

fn sized(cell: El, width: Option<f32>) -> El {
    match width {
        Some(w) => cell.w(w),
        None => cell.grow(1.0).min_w(0.0),
    }
}

/// A table of rows the reader can click. Each row is made with `table_row`.
/// On a phone the column titles are left out: its rows are made with `list_row`.
pub fn table(key: &str, cols: &[Column], rows: Vec<El>) -> El {
    let t = theme();
    let mut c = col().key(key.to_string()).radius(radius::LG).fill(t.card).border(1.0, t.card_border).clip_rounded(radius::LG);
    if !phone() {
        let mut head = row().key("head").gap(16.0).px(16.0).h(36.0).center_y();
        for (title, w) in cols {
            head = head.child(sized(label(title.to_uppercase()), *w));
        }
        c = c.child(head);
    }
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 || !phone() {
            c = c.child(el().h(1.0).w_full().fill(t.card_border));
        }
        c = c.child(r);
    }
    c
}

/// A table row as a phone shows it: the name (and a tag beside it), then tags and facts on a
/// line under it.
pub fn list_row(key: String, name: String, badge: Option<El>, tags: Vec<El>, facts: String) -> El {
    let t = theme();
    let mut top = row().gap(8.0).center_y().child(text(name.clone()).font(type_::TITLE).color(t.text).shrink().min_w(0.0).truncate());
    if let Some(b) = badge {
        top = top.child(b);
    }
    let mut under = row().gap(6.0).center_y().flex_wrap();
    for tag in tags {
        under = under.child(tag);
    }
    if !facts.is_empty() {
        under = under.child(text(facts).font(type_::BODY).color(t.text_secondary));
    }
    col()
        .key(key)
        .role("button")
        .label(name)
        .focusable(true)
        .gap(6.0)
        .px(16.0)
        .py(12.0)
        .min_h(TOUCH + 8.0)
        .hover(t.hover)
        .press(t.press)
        .child(top)
        .child(under)
}

/// One clickable table row; `cells` line up with the table's columns.
pub fn table_row(key: String, name: String, cols: &[Column], cells: Vec<El>) -> El {
    let t = theme();
    let mut r = row().key(key).role("button").label(name).focusable(true).gap(16.0).px(16.0).py(10.0).min_h(48.0).center_y().hover(t.hover).press(t.press);
    for (cell, (_, w)) in cells.into_iter().zip(cols) {
        r = r.child(sized(cell, *w));
    }
    r
}

/// Plain cell text that cuts off with an ellipsis when too long.
pub fn cell(s: impl Into<String>) -> El {
    text(s.into()).font(type_::BODY).color(theme().text).truncate()
}

pub fn cell_dim(s: impl Into<String>) -> El {
    text(s.into()).font(type_::BODY).color(theme().text_secondary).truncate()
}
