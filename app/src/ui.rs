//! Small shared pieces: colours, buttons, cards and headings.

use rune::tok::{self, Theme, radius, type_};
use rune::{Color, El, TextStyle, col, el, row, text};

pub const HERO: TextStyle = TextStyle::new(28.0, 700.0);
pub const H2: TextStyle = TextStyle::new(17.0, 650.0);
pub const TIMER: TextStyle = TextStyle::new(88.0, 700.0);
pub const BIG: TextStyle = TextStyle::new(22.0, 650.0);

/// Below this content width, small icon buttons drop their words and keep the tooltip.
pub const COMPACT_BELOW: f32 = 980.0;

thread_local! {
    static COMPACT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Set once per frame from the content width.
pub fn set_compact(on: bool) {
    COMPACT.with(|c| c.set(on));
}

pub fn compact() -> bool {
    COMPACT.with(|c| c.get())
}

pub fn theme() -> Theme {
    tok::theme(true)
}

pub fn accent() -> Color {
    tok::accent(0, true)
}

pub fn good() -> Color {
    Color::srgb(0x4CC778)
}

/// Sets (repeated groups of steps): violet, apart from exercise blue, warm-up orange and
/// cool-down green.
pub fn set_color() -> Color {
    Color::srgb(0xB18CFF)
}

pub fn warn() -> Color {
    Color::srgb(0xFAA838)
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
    Color::srgb(0xE5484D)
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
    el().px(8.0).h(20.0).center().radius(10.0).fill(color.alpha(0.18)).child(text(s.into()).font(type_::LABEL).color(color))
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
pub fn table(key: &str, cols: &[Column], rows: Vec<El>) -> El {
    let t = theme();
    let mut head = row().key("head").gap(16.0).px(16.0).h(36.0).center_y();
    for (title, w) in cols {
        head = head.child(sized(label(title.to_uppercase()), *w));
    }
    let mut c = col().key(key.to_string()).radius(radius::LG).fill(t.card).border(1.0, t.card_border).clip_rounded(radius::LG).child(head);
    for r in rows {
        c = c.child(el().h(1.0).w_full().fill(t.card_border)).child(r);
    }
    c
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
