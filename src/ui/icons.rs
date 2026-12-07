//! Icons, hand-drawn as SVG on one 24-unit grid.
//!
//! Every mark shares the same geometry rules — a 24-unit box, one stroke weight with round caps
//! and joins, content kept inside a 2.9..21.1 frame — so the set reads as one family at every
//! size the app draws it (13 pt in a row up to 64 pt in the scanner placeholder). A glyph only
//! goes heavier where it would otherwise vanish at 13 pt. Rune draws each body in the
//! element's colour; the brand marks at the bottom keep their source artwork.
//! Each glyph is hidden from assistive tech: the control around it is labelled.

use rune::{Color, El, Icon};

use crate::model::Asset;

/// An SVG glyph on the shared line grid. The root carries the paint attributes every element
/// inherits; a body only adds its own shapes (and a heavier weight where an icon needs one).
macro_rules! mark {
    ($name:literal, $body:literal) => {
        Icon::svg(
            $name,
            concat!(
                r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</svg>"
            ),
        )
    };
}

/// Draws `mark` at `size`, tinted `color`. Decorative: the control around it carries the label.
fn glyph(mark: &'static Icon, size: f32, color: Color) -> El {
    rune::icon(mark, size)
        .color(color)
        .a11y_hidden()
        .role("presentation")
}

// ------------------------------------------------------------------ direction

/// Back: the chevron the header's left control draws.
const BACK: Icon = mark!("back", r#"<path d="M15 5.25 9 12l6 6.75"/>"#);

pub fn back(size: f32, color: Color) -> El {
    glyph(&BACK, size, color)
}

/// Forward: the hint that a row opens a page.
const CHEVRON_RIGHT: Icon = mark!("chevron-right", r#"<path d="M9 5.25 15 12l-6 6.75"/>"#);

pub fn chevron_right(size: f32, color: Color) -> El {
    glyph(&CHEVRON_RIGHT, size, color)
}

// ------------------------------------------------------------------ actions

/// Copy: two sheets, the near one whole, the far one tucked behind it.
const COPY: Icon = mark!(
    "copy",
    r#"<rect x="8.6" y="8.6" width="12.4" height="12.4" rx="2.6"/><path d="M15.4 8.6V6.2a2.6 2.6 0 0 0-2.6-2.6H6.2A2.6 2.6 0 0 0 3.6 6.2v6.6a2.6 2.6 0 0 0 2.6 2.6h2.4"/>"#
);

pub fn copy(size: f32, color: Color) -> El {
    glyph(&COPY, size, color)
}

/// Edit: a pencil outlined as one shape, with a short rule where the tip meets the body. The
/// body is drawn as a closed wedge rather than a parallel pair of lines, so it stays a pencil
/// at 16 pt instead of reading as a slash.
const EDIT: Icon = mark!(
    "edit",
    r#"<path d="M4.9 19.1 5.65 15.1 15.8 4.95a1.9 1.9 0 0 1 2.7 0l.55.55a1.9 1.9 0 0 1 0 2.7L8.85 18.35Z"/><path d="M14.25 6.5 17.5 9.75"/>"#
);

pub fn edit(size: f32, color: Color) -> El {
    glyph(&EDIT, size, color)
}

/// Settings: an eight-tooth cog with a hollow hub. Sliders read as an equaliser at 21 pt, and
/// ring knobs turn to mush at 17; a cog is the one signifier that survives every size.
const SETTINGS: Icon = mark!(
    "settings",
    r#"<path d="M21.06 10.4 21.06 13.6 18.63 13.9 18.03 15.35 19.54 17.28 17.28 19.54 15.35 18.03 13.9 18.63 13.6 21.06 10.4 21.06 10.1 18.63 8.65 18.03 6.72 19.54 4.46 17.28 5.97 15.35 5.37 13.9 2.94 13.6 2.94 10.4 5.37 10.1 5.97 8.65 4.46 6.72 6.72 4.46 8.65 5.97 10.1 5.37 10.4 2.94 13.6 2.94 13.9 5.37 15.35 5.97 17.28 4.46 19.54 6.72 18.03 8.65 18.63 10.1Z"/><circle cx="12" cy="12" r="2.9"/>"#
);

pub fn settings(size: f32, color: Color) -> El {
    glyph(&SETTINGS, size, color)
}

/// Money leaving: an arrow straight up. The diagonal arrow it replaced read as a tick.
const SEND: Icon = mark!(
    "send",
    r#"<path d="M12 19.4V5.2M6.6 10.6 12 5.2l5.4 5.4"/>"#
);

pub fn send(size: f32, color: Color) -> El {
    glyph(&SEND, size, color)
}

/// Money arriving: the same arrow, reversed. The pair reads together, so neither carries a tray
/// the other lacks.
const RECEIVE: Icon = mark!(
    "receive",
    r#"<path d="M12 4.6v14.2M6.6 13.4 12 18.8l5.4-5.4"/>"#
);

pub fn receive(size: f32, color: Color) -> El {
    glyph(&RECEIVE, size, color)
}

/// Refresh: an open ring with a solid, forward-pointing head in its gap. The corner bracket it
/// replaced read as a square at 24 pt.
const REFRESH: Icon = mark!(
    "refresh",
    r#"<path d="M19.61 14.77A8.1 8.1 0 1 1 13.41 4.02"/><path d="M17.94 4.82 12.91 6.88 13.91 1.16Z" fill="currentColor" stroke="none"/>"#
);

pub fn refresh(size: f32, color: Color) -> El {
    glyph(&REFRESH, size, color)
}

/// Scan: four viewfinder corners around the rule the camera reads along. A QR mark says "this is
/// a code"; the brackets say "point the camera here", which is what the field's button does.
const SCAN: Icon = mark!(
    "scan",
    r#"<path d="M4 9V6.4A2.4 2.4 0 0 1 6.4 4H9"/><path d="M15 4h2.6A2.4 2.4 0 0 1 20 6.4V9"/><path d="M20 15v2.6a2.4 2.4 0 0 1-2.4 2.4H15"/><path d="M9 20H6.4A2.4 2.4 0 0 1 4 17.6V15"/><path d="M4.6 12h14.8"/>"#
);

pub fn scan(size: f32, color: Color) -> El {
    glyph(&SCAN, size, color)
}

// ------------------------------------------------------------------ status

/// Confirm: a tick a touch heavier than the line icons, so it stays legible inside a small box.
const CHECK: Icon = mark!(
    "check",
    r#"<path d="M4.9 12.6 9.8 17.4 19.3 7.1" stroke-width="2.1"/>"#
);

pub fn check(size: f32, color: Color) -> El {
    glyph(&CHECK, size, color)
}

/// Caution: a triangle with a bar and a dot, not a drawn exclamation glyph.
const ALERT: Icon = mark!(
    "alert",
    r#"<path d="M12 4.4 20.8 19.5H3.2z"/><path d="M12 9.6v4.8" stroke-width="2"/><circle cx="12" cy="17.3" r="1.05" fill="currentColor" stroke="none"/>"#
);

pub fn alert(size: f32, color: Color) -> El {
    glyph(&ALERT, size, color)
}

// ------------------------------------------------------------------ objects

/// A key: ring, shaft and two teeth, at the diagonal every key icon uses.
const KEY: Icon = mark!(
    "key",
    r#"<circle cx="7.8" cy="7.8" r="3.5"/><path d="M10.3 10.3 20.2 20.2M16.5 16.5l2-2M18.6 18.6l1.8-1.8"/>"#
);

pub fn key(size: f32, color: Color) -> El {
    glyph(&KEY, size, color)
}

/// A document with its folded corner: the backup file.
const FILE: Icon = mark!(
    "file",
    r#"<path d="M13.6 3.4H6.9a2.4 2.4 0 0 0-2.4 2.4v12.4a2.4 2.4 0 0 0 2.4 2.4h10.2a2.4 2.4 0 0 0 2.4-2.4V8.6z"/><path d="M13.6 3.4v5.2h5.9"/>"#
);

pub fn file(size: f32, color: Color) -> El {
    glyph(&FILE, size, color)
}

/// A shield: straight shoulders, a curved point. The lock screen's glyph and the token's guard.
const SHIELD: Icon = mark!(
    "shield",
    r#"<path d="M12 3.5 4.8 6.2v5.2c0 4.3 2.8 7.4 7.2 9.2 4.4-1.8 7.2-4.9 7.2-9.2V6.2z"/>"#
);

pub fn shield(size: f32, color: Color) -> El {
    glyph(&SHIELD, size, color)
}

/// The lock screen's shield: the same outline with a keyhole, so the one large glyph says both
/// "protected" and "locked". A separate glyph because the keyhole turns to mush at 15 pt.
const LOCK_SHIELD: Icon = mark!(
    "lock-shield",
    r#"<path d="M12 3.5 4.8 6.2v5.2c0 4.3 2.8 7.4 7.2 9.2 4.4-1.8 7.2-4.9 7.2-9.2V6.2z"/><circle cx="12" cy="10.4" r="1.95" fill="currentColor" stroke="none"/><path d="M12 11.5 13.6 15.1 10.4 15.1Z" fill="currentColor" stroke="none"/>"#
);

pub fn lock_shield(size: f32, color: Color) -> El {
    glyph(&LOCK_SHIELD, size, color)
}

/// Searching: a lens with its handle at the lower right.
pub const SEARCH: Icon = mark!(
    "search",
    r#"<circle cx="10.7" cy="10.7" r="6.4"/><path d="M15.4 15.4 20 20"/>"#
);

pub fn search(size: f32, color: Color) -> El {
    glyph(&SEARCH, size, color)
}

/// Edit list: a pencil on the diagonal, with the rule it writes along.
const PENCIL: Icon = mark!(
    "pencil",
    r#"<path d="M4 20l4.4-1.1L19.6 7.7a2.1 2.1 0 0 0 0-3l-1.3-1.3a2.1 2.1 0 0 0-3 0L4.1 14.6z"/><path d="M13.6 5.1l5.3 5.3"/>"#
);

pub fn pencil(size: f32, color: Color) -> El {
    glyph(&PENCIL, size, color)
}

/// Move to top: an up arrow under a rule, the list shortcut's one action.
const MOVE_TOP: Icon = mark!(
    "move-top",
    r#"<path d="M5 4.6h14"/><path d="M12 20V8.4"/><path d="M6.8 13.6 12 8.4l5.2 5.2"/>"#
);

pub fn move_top(size: f32, color: Color) -> El {
    glyph(&MOVE_TOP, size, color)
}

/// The drag affordance: two columns of three dots. Decorative — the whole row drags.
const GRIP: Icon = mark!(
    "grip",
    r#"<circle cx="9.4" cy="6.6" r="1.35" fill="currentColor" stroke="none"/><circle cx="14.6" cy="6.6" r="1.35" fill="currentColor" stroke="none"/><circle cx="9.4" cy="12" r="1.35" fill="currentColor" stroke="none"/><circle cx="14.6" cy="12" r="1.35" fill="currentColor" stroke="none"/><circle cx="9.4" cy="17.4" r="1.35" fill="currentColor" stroke="none"/><circle cx="14.6" cy="17.4" r="1.35" fill="currentColor" stroke="none"/>"#
);

pub fn grip(size: f32, color: Color) -> El {
    glyph(&GRIP, size, color)
}

/// A bin: lid, handle and a can that tapers as it descends.
const TRASH: Icon = mark!(
    "trash",
    r#"<path d="M4.2 6.4h15.6M9.6 6.4V4.9a1.5 1.5 0 0 1 1.5-1.5h1.8a1.5 1.5 0 0 1 1.5 1.5v1.5"/><path d="M6.3 6.4l.85 12.1a2 2 0 0 0 2 1.9h5.7a2 2 0 0 0 2-1.9l.85-12.1"/>"#
);

pub fn trash(size: f32, color: Color) -> El {
    glyph(&TRASH, size, color)
}

/// The globe: a circle, its equator seen edge-on, and one meridian. On a front-facing sphere the
/// equator is a straight diameter, so a curved one would read as a tilted planet.
const GLOBE: Icon = mark!(
    "globe",
    r#"<circle cx="12" cy="12" r="8.4"/><path d="M3.6 12h16.8"/><ellipse cx="12" cy="12" rx="3.7" ry="8.4"/>"#
);

pub fn globe(size: f32, color: Color) -> El {
    glyph(&GLOBE, size, color)
}

/// A wallet: the body, a clasp that bulges into it, and the clasp's stud. The outline breaks at
/// the clasp so the two never draw the same edge twice.
const WALLET: Icon = mark!(
    "wallet",
    r#"<path d="M20 9V7a3 3 0 0 0-3-3H6.6A3.6 3.6 0 0 0 3 7.6v8.8a3.6 3.6 0 0 0 3.6 3.6H17a3 3 0 0 0 3-3v-2"/><path d="M20 9h-4.2a3 3 0 0 0 0 6H20"/><circle cx="18.2" cy="12" r="1" fill="currentColor" stroke="none"/>"#
);

pub fn wallet(size: f32, color: Color) -> El {
    glyph(&WALLET, size, color)
}

/// Three finder squares and data modules: the address-scanner placeholder.
const QR: Icon = mark!(
    "qr",
    r#"<rect x="3" y="3" width="7" height="7" rx="1.6"/><rect x="14" y="3" width="7" height="7" rx="1.6"/><rect x="3" y="14" width="7" height="7" rx="1.6"/><rect x="5.3" y="5.3" width="2.4" height="2.4" rx="0.5" fill="currentColor" stroke="none"/><rect x="16.3" y="5.3" width="2.4" height="2.4" rx="0.5" fill="currentColor" stroke="none"/><rect x="5.3" y="16.3" width="2.4" height="2.4" rx="0.5" fill="currentColor" stroke="none"/><path d="M14.2 14.2h2.2v2.2h-2.2zM18.8 14.2h2v2h-2zM14.2 18.8h2.2v2.2h-2.2z" fill="currentColor" stroke="none"/>"#
);

pub fn qr(size: f32, color: Color) -> El {
    glyph(&QR, size, color)
}

/// A camera body with a lens, for the live-scan status line.
const CAMERA: Icon = mark!(
    "camera",
    r#"<rect x="2.8" y="6.6" width="18.4" height="12.8" rx="3"/><path d="M8.4 6.6l1.35-2.3h4.5l1.35 2.3"/><circle cx="12" cy="13" r="3.7"/>"#
);

pub fn camera(size: f32, color: Color) -> El {
    glyph(&CAMERA, size, color)
}

// ------------------------------------------------------------------ window

/// The titlebar's minimize: one short rule, the same weight as close.
const MINIMIZE: Icon = mark!("minimize", r#"<path d="M5.4 12h13.2" stroke-width="2"/>"#);

pub fn minimize(size: f32, color: Color) -> El {
    glyph(&MINIMIZE, size, color)
}

/// The titlebar's close: two crossing rules.
const CLOSE: Icon = mark!(
    "close",
    r#"<path d="M6.2 6.2 17.8 17.8M17.8 6.2 6.2 17.8" stroke-width="2"/>"#
);

pub fn close(size: f32, color: Color) -> El {
    glyph(&CLOSE, size, color)
}

// ------------------------------------------------------------- svg glyphs

/// The New action's plus. It is SVG, not a canvas polygon: the round caps and the weight stay
/// exact at every scale, and the long 24-unit box leaves the glyph airy inside its button.
pub const PLUS: Icon = Icon::svg(
    "plus",
    r#"<svg viewBox="0 0 24 24"><path d="M12 5.75V18.25M5.75 12H18.25" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/></svg>"#,
);

// ------------------------------------------------------------- asset marks

/// The assets' brand glyphs as SVG: Polygon's loop, Tether's ₮, and Circle's dollar inside its
/// broken ring. They are drawn monochrome (no `fill` of their own) so Rune classifies them as
/// masks and the card tints them with `.color(..)` like every line icon above, instead of
/// importing the multi-colour logo artwork and fighting the card's gradient.
///
/// Each body keeps its source `viewBox`. The three files pad their glyph differently — Polygon
/// fills all 24 units, while Tether and Circle centre a much smaller mark in 32 — so
/// [`asset_mark`] pairs each one with the size that gives it the same optical weight.
pub const POL_MARK: Icon = Icon::svg(
    "pol",
    r#"<svg viewBox="0 0 24 24"><path d="m17.82 16.342 5.692-3.287A.98.98 0 0 0 24 12.21V5.635a.98.98 0 0 0-.488-.846l-5.693-3.286a.98.98 0 0 0-.977 0L11.15 4.789a.98.98 0 0 0-.489.846v11.747L6.67 19.686l-3.992-2.304v-4.61l3.992-2.304 2.633 1.52V8.896L7.158 7.658a.98.98 0 0 0-.977 0L.488 10.945a.98.98 0 0 0-.488.846v6.573a.98.98 0 0 0 .488.847l5.693 3.286a.981.981 0 0 0 .977 0l5.692-3.286a.98.98 0 0 0 .489-.846V6.618l.072-.041 3.92-2.263 3.99 2.305v4.609l-3.99 2.304-2.63-1.517v3.092l2.14 1.236a.981.981 0 0 0 .978 0v-.001Z"/></svg>"#,
);

/// Tether's ₮; its mark spans about half of the 32-unit box.
pub const USDT_MARK: Icon = Icon::svg(
    "usdt",
    r#"<svg viewBox="0 0 32 32"><path d="M17.922 17.383v-.002c-.11.008-.677.042-1.942.042-1.01 0-1.721-.03-1.971-.042v.003c-3.888-.171-6.79-.848-6.79-1.658 0-.809 2.902-1.486 6.79-1.66v2.644c.254.018.982.061 1.988.061 1.207 0 1.812-.05 1.925-.06v-2.643c3.88.173 6.775.85 6.775 1.658 0 .81-2.895 1.485-6.775 1.657m0-3.59v-2.366h5.414V7.819H8.595v3.608h5.414v2.365c-4.4.202-7.709 1.074-7.709 2.118 0 1.044 3.309 1.915 7.709 2.118v7.582h3.913v-7.584c4.393-.202 7.694-1.073 7.694-2.116 0-1.043-3.301-1.914-7.694-2.117"/></svg>"#,
);

/// Circle's USD Coin mark: the dollar sign between the two arcs of a broken ring.
pub const USDC_MARK: Icon = Icon::svg(
    "usdc",
    r#"<svg viewBox="0 0 32 32"><path d="M20.022 18.124c0-2.124-1.28-2.852-3.84-3.156-1.828-.243-2.193-.728-2.193-1.578 0-.85.61-1.396 1.828-1.396 1.097 0 1.707.364 2.011 1.275a.458.458 0 0 0 .427.303h.975a.416.416 0 0 0 .427-.425v-.06a3.04 3.04 0 0 0-2.743-2.489V9.142c0-.243-.183-.425-.487-.486h-.915c-.243 0-.426.182-.487.486v1.396c-1.829.242-2.986 1.456-2.986 2.974 0 2.002 1.218 2.791 3.778 3.095 1.707.303 2.255.668 2.255 1.639 0 .97-.853 1.638-2.011 1.638-1.585 0-2.133-.667-2.316-1.578-.06-.242-.244-.364-.427-.364h-1.036a.416.416 0 0 0-.426.425v.06c.243 1.518 1.219 2.61 3.23 2.914v1.457c0 .242.183.425.487.485h.915c.243 0 .426-.182.487-.485V21.34c1.829-.303 3.047-1.578 3.047-3.217z"/><path d="M12.892 24.497c-4.754-1.7-7.192-6.98-5.424-11.653.914-2.55 2.925-4.491 5.424-5.402.244-.121.365-.303.365-.607v-.85c0-.242-.121-.424-.365-.485-.061 0-.183 0-.244.06a10.895 10.895 0 0 0-7.13 13.717c1.096 3.4 3.717 6.01 7.13 7.102.244.121.488 0 .548-.243.061-.06.061-.122.061-.243v-.85c0-.182-.182-.424-.365-.546zm6.46-18.936c-.244-.122-.488 0-.548.242-.061.061-.061.122-.061.243v.85c0 .243.182.485.365.607 4.754 1.7 7.192 6.98 5.424 11.653-.914 2.55-2.925 4.491-5.424 5.402-.244.121-.365.303-.365.607v.85c0 .242.121.424.365.485.061 0 .183 0 .244-.06a10.895 10.895 0 0 0 7.13-13.717c-1.096-3.46-3.778-6.07-7.13-7.162z"/></svg>"#,
);

/// The app's own mark: the white hexagon and its keyhole from the desktop icon, in one mask
/// whose keyhole is cut out (even-odd). Tinted with the badge's white it reproduces the icon, and
/// the hole lets the brand badge underneath show through as the icon's keyhole does.
pub const APP_MARK: Icon = Icon::svg(
    "app-mark",
    r#"<svg viewBox="0 0 100 100"><path fill-rule="evenodd" d="M96 50L73 89.84L27 89.84L4 50L27 10.16L73 10.16ZM50 24A14 14 0 0 1 62.12 45C62 56 60 62 60 66A10 10 0 1 1 40 66C40 62 38 56 37.88 45A14 14 0 0 1 50 24Z"/></svg>"#,
);

// The loading orbit, all on the same 100-unit box so the three stack exactly: the quiet ring the
// comet travels, the comet's bright head and a slower, dimmer arc inside it. Strokes are
// `currentColor`, so `.color(..)` tints each one like every line icon above.
pub const ORBIT_RING: Icon = Icon::svg(
    "orbit-ring",
    r#"<svg viewBox="0 0 100 100"><circle cx="50" cy="50" r="47" fill="none" stroke="currentColor" stroke-width="1.5"/></svg>"#,
);
pub const ORBIT_HEAD: Icon = Icon::svg(
    "orbit-head",
    r#"<svg viewBox="0 0 100 100"><path d="M50 3A47 47 0 0 1 96.29 58.16" fill="none" stroke="currentColor" stroke-width="4.5" stroke-linecap="round"/></svg>"#,
);
pub const ORBIT_TAIL: Icon = Icon::svg(
    "orbit-tail",
    r#"<svg viewBox="0 0 100 100"><path d="M15.23 59.32A36 36 0 0 1 40.68 15.23" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"/></svg>"#,
);

/// An asset's brand mark, tinted with `color` and sized for the balance card's badge. The
/// marks are decorative beside the ticker that already names the asset, so they are hidden from
/// assistive tech.
pub fn asset_mark(asset: Asset, color: Color) -> El {
    let (mark, size) = match asset {
        Asset::Pol => (&POL_MARK, 20.0),
        Asset::Usdt => (&USDT_MARK, 32.0),
        Asset::Usdc => (&USDC_MARK, 28.0),
    };
    rune::icon(mark, size)
        .color(color)
        .a11y_hidden()
        .role("presentation")
}
