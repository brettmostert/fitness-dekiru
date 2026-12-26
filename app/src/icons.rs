//! Line icons for the sidebar, drawn on a 16-point grid and tinted with `.color()`.

use rune::Icon;

const fn line(name: &'static str, body: &'static str) -> Icon {
    Icon { name, view: 16.0, body }
}

pub static TODAY: Icon = line(
    "kb-today",
    r#"<path d="M2.5 4.5H13.5V13.5H2.5Z M2.5 7H13.5 M5.5 2.5V5.5 M10.5 2.5V5.5" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/><circle cx="8" cy="10.2" r="1.4" fill="currentColor"/>"#,
);

pub static PLANS: Icon = line(
    "kb-plans",
    r#"<path d="M2.5 2.5H13.5V13.5H2.5Z M2.5 6.2H13.5 M2.5 9.8H13.5 M6.2 2.5V13.5 M9.8 2.5V13.5" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round" fill="none"/>"#,
);

pub static WORKOUTS: Icon = line(
    "kb-workouts",
    r#"<path d="M5.5 6.5C5 4 5.8 2.5 8 2.5C10.2 2.5 11 4 10.5 6.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" fill="none"/><circle cx="8" cy="9.8" r="3.8" stroke="currentColor" stroke-width="1.4" fill="none"/>"#,
);

pub static ROUTINES: Icon = line(
    "kb-routines",
    r#"<path d="M3 7.5A5 5 0 0 1 12.2 5 M13 8.5A5 5 0 0 1 3.8 11 M12.5 2.5V5.3H9.7 M3.5 13.5V10.7H6.3" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
);

pub static EXERCISES: Icon = line(
    "kb-exercises",
    r#"<path d="M1.5 8H14.5 M3.5 5.5V10.5 M5.5 4V12 M12.5 5.5V10.5 M10.5 4V12" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" fill="none"/>"#,
);

pub static HISTORY: Icon = line(
    "kb-history",
    r#"<circle cx="8" cy="8" r="5.5" stroke="currentColor" stroke-width="1.3" fill="none"/><path d="M8 5V8L10 9.5" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
);

pub static SETTINGS: Icon = line(
    "kb-settings",
    r#"<path d="M2.5 4.5H13.5 M2.5 8H13.5 M2.5 11.5H13.5" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" fill="none"/><circle cx="5.5" cy="4.5" r="1.5" fill="currentColor"/><circle cx="10.5" cy="8" r="1.5" fill="currentColor"/><circle cx="7" cy="11.5" r="1.5" fill="currentColor"/>"#,
);

/// « and »: collapse or open the sidebar.
pub static COLLAPSE: Icon = line(
    "kb-collapse",
    r#"<path d="M8 4L4 8L8 12 M12.5 4L8.5 8L12.5 12" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
);

pub static EXPAND: Icon = line(
    "kb-expand",
    r#"<path d="M3.5 4L7.5 8L3.5 12 M8 4L12 8L8 12" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
);

/// The player's views: the video large, the picture with details, and the clock alone.
pub static LOOK_VIDEO: Icon = line(
    "kb-look-video",
    r#"<path d="M2.5 2.5H13.5V10H2.5Z M2.5 13.2H13.5" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
);

pub static LOOK_CLASSIC: Icon = line(
    "kb-look-classic",
    r#"<path d="M2.5 2.5H7.5V7H2.5Z M10 3.5H13.5 M10 6H12.5 M2.5 10H13.5 M2.5 13H10" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
);

pub static LOOK_CLOCK: Icon = line(
    "kb-look-clock",
    r#"<circle cx="8" cy="9" r="5" stroke="currentColor" stroke-width="1.3" fill="none"/><path d="M8 6.5V9L9.6 10.3 M6 1.8H10" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
);
