//! Line icons drawn as vector paths: no image files, no font glyphs to go missing.
//!
//! Every line icon is designed in a 20×20 box, stretched to the element's size, and stroked at a
//! constant visual weight. The asset marks at the bottom are brand glyphs kept as SVG instead.
//! Each is hidden from assistive tech: the control around it carries the label.

use rune::{Color, El, Icon, LineCap, Shape, canvas_with};

use crate::model::Asset;

const BOX: f32 = 20.0;

fn icon(size: f32, draw: impl Fn([f32; 2]) -> Shape + 'static) -> El {
    canvas_with(move |[w, h], _| draw([w, h]))
        .size(size, size)
        .a11y_hidden()
        .role("presentation")
}

/// Points in the 20-box scaled to `size` (icons are square, so one factor).
fn p(s: f32, x: f32, y: f32) -> [f32; 2] {
    [x * s, y * s]
}

fn path(s: f32, points: &[(f32, f32)], closed: bool, width: f32, color: Color) -> Shape {
    let pts: Vec<[f32; 2]> = points.iter().map(|(x, y)| p(s, *x, *y)).collect();
    Shape::new().stroke_with(pts, closed, width * s, LineCap::Round, color)
}

fn circle_points(s: f32, cx: f32, cy: f32, r: f32) -> Vec<[f32; 2]> {
    let steps = 24;
    (0..steps)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / steps as f32;
            [cx * s + a.cos() * r * s, cy * s + a.sin() * r * s]
        })
        .collect()
}

pub fn back(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        path(
            s,
            &[(12.5, 4.0), (7.0, 10.0), (12.5, 16.0)],
            false,
            1.9,
            color,
        )
    })
}

pub fn chevron_right(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        path(
            s,
            &[(8.0, 4.5), (13.5, 10.0), (8.0, 15.5)],
            false,
            1.8,
            color,
        )
    })
}

pub fn copy(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        path(
            s,
            &[(7.5, 3.5), (16.5, 3.5), (16.5, 12.5), (13.0, 12.5)],
            false,
            1.7,
            color,
        )
        .stroke_with(
            path_points(s, &[(12.5, 7.5), (3.5, 7.5), (3.5, 16.5), (12.5, 16.5)]),
            false,
            1.7 * s,
            LineCap::Round,
            color,
        )
    })
}

pub fn settings(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        // Two rails with an outlined knob each: solid knobs disappear into the rail at 18 px.
        let mut shape = path(s, &[(3.5, 7.0), (16.5, 7.0)], false, 1.8, color).stroke_with(
            path_points(s, &[(3.5, 13.0), (16.5, 13.0)]),
            false,
            1.8 * s,
            LineCap::Round,
            color,
        );
        for (x, y) in [(13.0, 7.0), (7.0, 13.0)] {
            shape = shape.fill(circle_points(s, x, y, 2.4), color).stroke_with(
                circle_points(s, x, y, 2.4),
                true,
                1.2 * s,
                LineCap::Round,
                color,
            );
        }
        shape
    })
}

/// Money leaving: an arrow straight up. The diagonal arrow it replaced read as a tick.
pub fn send(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        path(s, &[(10.0, 16.0), (10.0, 5.0)], false, 1.9, color).stroke_with(
            path_points(s, &[(6.4, 8.6), (10.0, 5.0), (13.6, 8.6)]),
            false,
            1.9 * s,
            LineCap::Round,
            color,
        )
    })
}

/// Money arriving: an arrow straight down into a tray.
pub fn receive(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        path(s, &[(10.0, 4.0), (10.0, 12.5)], false, 1.9, color)
            .stroke_with(
                path_points(s, &[(6.4, 9.0), (10.0, 12.6), (13.6, 9.0)]),
                false,
                1.9 * s,
                LineCap::Round,
                color,
            )
            .stroke_with(
                path_points(s, &[(4.0, 14.5), (4.0, 16.5), (16.0, 16.5), (16.0, 14.5)]),
                false,
                1.9 * s,
                LineCap::Round,
                color,
            )
    })
}

pub fn check(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        path(
            s,
            &[(4.0, 10.5), (8.0, 14.5), (16.0, 5.5)],
            false,
            2.0,
            color,
        )
    })
}

pub fn alert(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        path(
            s,
            &[(10.0, 3.5), (17.5, 16.5), (2.5, 16.5)],
            true,
            1.7,
            color,
        )
        .stroke_with(
            path_points(s, &[(10.0, 8.0), (10.0, 11.8)]),
            false,
            1.8 * s,
            LineCap::Round,
            color,
        )
        .fill(circle_points(s, 10.0, 14.2, 0.95), color)
    })
}

pub fn minimize(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        path(s, &[(5.5, 10.0), (14.5, 10.0)], false, 1.9, color)
    })
}

pub fn close(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        path(s, &[(5.5, 5.5), (14.5, 14.5)], false, 1.9, color).stroke_with(
            path_points(s, &[(14.5, 5.5), (5.5, 14.5)]),
            false,
            1.9 * s,
            LineCap::Round,
            color,
        )
    })
}

pub fn refresh(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        let start = -std::f32::consts::FRAC_PI_3;
        let sweep = std::f32::consts::TAU * 0.8;
        let arc: Vec<[f32; 2]> = (0..=18)
            .map(|i| {
                let a = start + sweep * i as f32 / 18.0;
                [10.0 * s + a.cos() * 6.2 * s, 10.0 * s + a.sin() * 6.2 * s]
            })
            .collect();
        let head: Vec<[f32; 2]> = [(13.6, 4.0), (16.2, 7.4), (12.2, 8.6)]
            .iter()
            .map(|(x, y)| p(s, *x, *y))
            .collect();
        Shape::new()
            .stroke_with(arc, false, 1.7 * s, LineCap::Round, color)
            .stroke_with(head, false, 1.7 * s, LineCap::Round, color)
    })
}

pub fn key(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        Shape::new()
            .stroke_with(
                circle_points(s, 7.2, 7.4, 3.0),
                true,
                1.7 * s,
                LineCap::Round,
                color,
            )
            .stroke_with(
                path_points(s, &[(9.4, 9.6), (16.5, 16.7)]),
                false,
                1.7 * s,
                LineCap::Round,
                color,
            )
            .stroke_with(
                path_points(s, &[(13.4, 13.6), (15.4, 11.6)]),
                false,
                1.7 * s,
                LineCap::Round,
                color,
            )
            .stroke_with(
                path_points(s, &[(15.3, 15.5), (17.0, 13.8)]),
                false,
                1.7 * s,
                LineCap::Round,
                color,
            )
    })
}

pub fn file(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        Shape::new()
            .stroke_with(
                path_points(
                    s,
                    &[(5.0, 3.0), (11.8, 3.0), (16.0, 7.2), (16.0, 17.0), (5.0, 17.0)],
                ),
                true,
                1.7 * s,
                LineCap::Round,
                color,
            )
            .stroke_with(
                path_points(s, &[(11.8, 3.0), (11.8, 7.2), (16.0, 7.2)]),
                false,
                1.7 * s,
                LineCap::Round,
                color,
            )
    })
}

pub fn shield(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        let outline = [
            (10.0, 3.0),
            (16.5, 5.5),
            (16.5, 10.0),
            (15.0, 13.5),
            (10.0, 17.0),
            (5.0, 13.5),
            (3.5, 10.0),
            (3.5, 5.5),
        ];
        path(s, &outline, true, 1.7, color)
    })
}

pub fn trash(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        Shape::new()
            .stroke_with(
                path_points(s, &[(3.5, 6.0), (16.5, 6.0)]),
                false,
                1.8 * s,
                LineCap::Round,
                color,
            )
            .stroke_with(
                path_points(s, &[(8.0, 6.0), (8.0, 3.8), (12.0, 3.8), (12.0, 6.0)]),
                false,
                1.8 * s,
                LineCap::Round,
                color,
            )
            .stroke_with(
                path_points(s, &[(5.5, 6.0), (6.4, 16.5), (13.6, 16.5), (14.5, 6.0)]),
                false,
                1.8 * s,
                LineCap::Round,
                color,
            )
    })
}

pub fn globe(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        Shape::new()
            .stroke_with(
                circle_points(s, 10.0, 10.0, 7.0),
                true,
                1.6 * s,
                LineCap::Round,
                color,
            )
            .stroke_with(
                path_points(s, &[(3.2, 10.0), (16.8, 10.0)]),
                false,
                1.6 * s,
                LineCap::Round,
                color,
            )
            .stroke_with(
                ellipse_points(s, 10.0, 10.0, 3.2, 7.0),
                true,
                1.6 * s,
                LineCap::Round,
                color,
            )
    })
}

fn ellipse_points(s: f32, cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<[f32; 2]> {
    let steps = 24;
    (0..=steps)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / steps as f32;
            [cx * s + a.cos() * rx * s, cy * s + a.sin() * ry * s]
        })
        .collect()
}

pub fn wallet(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        Shape::new()
            .stroke_with(
                rect_outline(s, 3.0, 5.0, 17.0, 15.5),
                true,
                1.7 * s,
                LineCap::Round,
                color,
            )
            .stroke_with(
                path_points(s, &[(3.0, 8.0), (13.0, 8.0), (13.0, 12.5), (3.0, 12.5)]),
                false,
                1.7 * s,
                LineCap::Round,
                color,
            )
            .fill(circle_points(s, 13.6, 10.25, 1.0), color)
    })
}

/// Three finder squares and a few data modules: the address-scanner placeholder.
pub fn qr(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        let mut shape = Shape::new();
        for (x, y) in [(3.0, 3.0), (13.4, 3.0), (3.0, 13.4)] {
            shape = shape.stroke_with(
                rect_outline(s, x, y, x + 3.6, y + 3.6),
                true,
                1.7 * s,
                LineCap::Round,
                color,
            );
            shape = shape.fill(rect_fill(s, x + 1.2, y + 1.2, x + 2.4, y + 2.4), color);
        }
        shape
            .fill(rect_fill(s, 13.4, 13.4, 14.8, 14.8), color)
            .fill(rect_fill(s, 16.1, 13.4, 17.0, 14.8), color)
            .fill(rect_fill(s, 13.4, 16.1, 14.8, 17.0), color)
    })
}

/// A camera body with a lens, for the live-scan status line.
pub fn camera(size: f32, color: Color) -> El {
    icon(size, move |[w, _]| {
        let s = w / BOX;
        Shape::new()
            .stroke_with(
                rect_outline(s, 2.8, 6.2, 17.2, 16.4),
                true,
                1.6 * s,
                LineCap::Round,
                color,
            )
            .stroke_with(
                path_points(s, &[(7.0, 6.2), (8.2, 4.0), (11.8, 4.0), (13.0, 6.2)]),
                false,
                1.6 * s,
                LineCap::Round,
                color,
            )
            .stroke_with(
                circle_points(s, 10.0, 11.3, 3.0),
                true,
                1.6 * s,
                LineCap::Round,
                color,
            )
    })
}

fn rect_fill(s: f32, x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<[f32; 2]> {
    path_points(s, &[(x0, y0), (x1, y0), (x1, y1), (x0, y1)])
}

fn rect_outline(s: f32, x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<[f32; 2]> {
    let mut pts = path_points(s, &[(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
    pts.push(p(s, x0, y0));
    pts
}

fn path_points(s: f32, points: &[(f32, f32)]) -> Vec<[f32; 2]> {
    points.iter().map(|(x, y)| p(s, *x, *y)).collect()
}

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
