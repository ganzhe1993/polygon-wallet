//! The send-address scanner: a live camera preview plus the image and clipboard entries.
//!
//! The camera preview is a `Pixels` handle updated by the capture thread, so this view never
//! does I/O. When capture is unavailable the screen says why; the image picker and clipboard
//! stay on screen as the fallback. Both paths hand text to `State::apply_scan_text`, which is
//! the only place that fills the recipient.

use rune::{El, SurfaceFit, col, el, text};

use crate::app::State;
use crate::i18n;
use crate::scan::ScanPhase;
use crate::theme::{metrics, AppTheme};
use crate::ui;
use crate::ui::icons;

pub fn scan(s: &State, t: &AppTheme) -> El {
    let top = ui::header(t, i18n::t("scan.title"), true, None);
    let mut items: Vec<El> = vec![preview(s, t)];

    if let Some(status) = status(s, t) {
        items.push(status);
    }
    if let Some(key) = s.scan.phase.error_key() {
        items.push(ui::notice(
            t,
            icons::alert(18.0, t.warn),
            i18n::t(key),
        ));
    }

    items.push(
        text(i18n::t("scan.hint"))
            .font(ui::BODY_LH)
            .color(t.muted)
            .w_full()
            .wrap(),
    );

    if s.scan.can_retry() {
        items.push(ui::secondary(
            t,
            i18n::t("scan.retry"),
            "scan/retry",
            |s: &mut State| s.retry_scan(),
        ));
    }

    // The two image entries are peers, not a hierarchy: stacked full-width they read as the
    // screen's main actions and push everything into one tall column. They share one row.
    items.push(ui::actions([
        ui::secondary_tx(
            t,
            i18n::t("scan.from_image"),
            "scan/from-image",
            |_s: &mut State, tx: &mut rune::Tx| {
                let options = rune::FileDialogOptions {
                    title: i18n::t("scan.from_image").to_string(),
                    ..Default::default()
                }
                .filter(i18n::t("scan.images"), &["png", "jpg", "jpeg"]);
                tx.pick_file(options, |s: &mut State, result, tx| match result {
                    Ok(Some(handle)) => {
                        s.request_scan_image(handle);
                        tx.instant();
                    }
                    Ok(None) => {}
                    Err(_) => {
                        s.scan_dialog_failed();
                        tx.instant();
                    }
                });
            },
        ),
        ui::secondary_tx(
            t,
            i18n::t("scan.from_clipboard"),
            "scan/from-clipboard",
            |_s: &mut State, tx: &mut rune::Tx| {
                tx.read_clipboard(|s: &mut State, content, tx| {
                    let Some(image) = content.image() else {
                        s.scan_fail("scan.clipboard_empty");
                        tx.instant();
                        return;
                    };
                    let png = image.png().to_vec();
                    s.request_scan_image_bytes(png);
                    tx.instant();
                });
            },
        ),
    ]));

    ui::swipe_back(ui::screen(s, "scan", t, top, ui::body(items), None))
}

/// The live frame when capture is running, otherwise a calm placeholder carrying the QR mark.
/// The reticle is painted on top so it frames whatever the camera shows.
fn preview(s: &State, t: &AppTheme) -> El {
    let live = matches!(
        s.scan.phase,
        ScanPhase::Starting | ScanPhase::Live | ScanPhase::Found
    );
    let panel = el()
        .key("scan/preview")
        .role("img")
        .label(i18n::t("scan.preview"))
        .w_full()
        .h(300.0)
        .radius(16.0)
        .fill(t.surface)
        .border(1.0, t.line_strong)
        .clip_rounded(16.0);

    let panel = if live {
        panel.child(
            el().key("scan/preview-frame")
                .w_full()
                .h_full()
                .pixels_fit(&s.scan.preview, SurfaceFit::Fill),
        )
    } else {
        panel.child(
            col()
                .key("scan/preview-empty")
                .w_full()
                .h_full()
                .center()
                .child(icons::qr(64.0, t.faint)),
        )
    };

    panel.child(
        el().key("scan/reticle")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .a11y_hidden()
            .child(
                el().size(210.0, 210.0)
                    .radius(18.0)
                    .border(1.5, t.brand.alpha(if live { 0.75 } else { 0.28 })),
            ),
    )
}

fn status(s: &State, t: &AppTheme) -> Option<El> {
    let (key, color) = match s.scan.phase {
        ScanPhase::Idle => ("scan.idle", t.muted),
        ScanPhase::Starting => ("scan.starting", t.muted),
        ScanPhase::Live => ("scan.live", t.brand),
        ScanPhase::Reading => ("scan.reading", t.brand),
        ScanPhase::Found => ("scan.found", t.ok),
        // The notice below carries the exact reason; repeating it here would say it twice.
        ScanPhase::Error(_) => return None,
    };
    Some(
        rune::row()
            .key("scan/status")
            .w_full()
            .gap(metrics::PAD)
            .center()
            .child(icons::camera(18.0, color))
            .child(text(i18n::t(key)).font(ui::LABEL).color(color)),
    )
}