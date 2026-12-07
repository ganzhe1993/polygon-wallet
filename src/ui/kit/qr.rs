use rune::{Color, El, Shape, canvas_with};

/// The dark modules of a QR code; the four-module quiet zone is added when painting.
pub(crate) struct QrCells {
    pub(crate) side: i32,
    pub(crate) dark: Vec<(i32, i32)>,
}

pub(crate) fn qr_cells(text: &str) -> QrCells {
    let Ok(code) = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium) else {
        return QrCells {
            side: 21,
            dark: Vec::new(),
        };
    };
    let side = code.size();
    let mut dark = Vec::new();
    for y in 0..side {
        for x in 0..side {
            if code.get_module(x, y) {
                dark.push((x, y));
            }
        }
    }
    QrCells { side, dark }
}

/// A scannable QR for `text`, painted as vector modules so it stays sharp at any window scale.
/// The white field and quiet zone are part of the element, so it scans in both themes.
pub fn qr(key: &str, text: &str, size: f32) -> El {
    const QUIET: i32 = 4;
    let cells = qr_cells(text);
    canvas_with(move |[w, h], _| {
        let total = cells.side + 2 * QUIET;
        let module = (w.min(h) / total as f32).floor().max(1.0);
        let drawn = total as f32 * module;
        let ox = (w - drawn) / 2.0;
        let oy = (h - drawn) / 2.0;
        let mut shape = Shape::new().rect([ox, oy, drawn, drawn], Color::WHITE);
        for &(x, y) in &cells.dark {
            shape = shape.rect(
                [
                    ox + (x + QUIET) as f32 * module,
                    oy + (y + QUIET) as f32 * module,
                    module,
                    module,
                ],
                Color::BLACK,
            );
        }
        shape
    })
    .key(key)
    .role("img")
    .label(crate::i18n::t("receive.qr"))
    .size(size, size)
}

