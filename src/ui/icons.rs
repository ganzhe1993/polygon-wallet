//! Line icons drawn as vector paths: no image files, no font glyphs to go missing.
//!
//! Every icon is designed in a 20×20 box, stretched to the element's size, and stroked at a
//! constant visual weight. Each is hidden from assistive tech: the control around it carries the
//! label.

use rune::{Color, El, LineCap, Shape, canvas_with};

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
