//! Wallet guide: how to use one wallet and what must never be lost. Opened from Settings →
//! About; everything here is static text, so the page has no keys, network calls or state.
//!
//! The page stays short on purpose: two everyday actions and the cautions that decide whether
//! the funds survive a lost phone, a lost password or a moved device.

use rune::{El, col, row, text};

use crate::app::State;
use crate::t;
use crate::theme::AppTheme;
use crate::ui::{self, icons};

pub fn guide(s: &State, t: &AppTheme) -> El {
    let top = ui::header(t, t!("guide.title"), true, None);
    let mut items: Vec<El> = Vec::new();

    items.push(
        text(t!("guide.intro"))
            .font(ui::BODY_LH)
            .color(t.muted)
            .w_full()
            .wrap(),
    );

    items.push(ui::section(t, t!("guide.use_title")));
    items.push(rows(
        t,
        vec![
            point(
                t,
                icons::receive(17.0, t.brand),
                t!("guide.use_receive_title"),
                t!("guide.use_receive_note"),
            ),
            point(
                t,
                icons::send(17.0, t.brand),
                t!("guide.use_send_title"),
                t!("guide.use_send_note"),
            ),
        ],
    ));

    items.push(ui::section(t, t!("guide.safety_title")));
    items.push(
        rows(
            t,
            vec![
                point(
                    t,
                    icons::alert(17.0, t.warn),
                    t!("guide.warn_password_title"),
                    t!("guide.warn_password_note"),
                ),
                point(
                    t,
                    icons::file(17.0, t.warn),
                    t!("guide.warn_backup_title"),
                    t!("guide.warn_backup_note"),
                ),
                point(
                    t,
                    icons::key(17.0, t.warn),
                    t!("guide.warn_qr_title"),
                    t!("guide.warn_qr_note"),
                ),
                point(
                    t,
                    icons::shield(17.0, t.warn),
                    t!("guide.warn_token_title"),
                    t!("guide.warn_token_note"),
                ),
                point(
                    t,
                    icons::trash(17.0, t.warn),
                    t!("guide.warn_remove_title"),
                    t!("guide.warn_remove_note"),
                ),
                point(
                    t,
                    icons::wallet(17.0, t.warn),
                    t!("guide.warn_single_title"),
                    t!("guide.warn_single_note"),
                ),
            ],
        )
        .key("guide/rules"),
    );

    items.push(ui::notice(
        t,
        icons::shield(15.0, t.muted),
        t!("guide.footer"),
    ));

    ui::screen(s, "guide", t, top, ui::body(items), None)
}

/// A card whose rows are separated by the same divider every settings card uses.
fn rows(t: &AppTheme, points: Vec<El>) -> El {
    let mut card = ui::card(t).gap(0.0);
    for (index, point) in points.into_iter().enumerate() {
        if index > 0 {
            card = card.child(ui::divider(t));
        }
        card = card.child(point);
    }
    card
}

/// One icon, a bold title and a quiet note that wraps at the phone's width.
fn point(t: &AppTheme, glyph: El, title: &'static str, note: &'static str) -> El {
    col()
        .w_full()
        .gap(4.0)
        .py(10.0)
        .child(
            row()
                .w_full()
                .gap(9.0)
                .center_y()
                .child(glyph)
                .child(
                    text(title)
                        .font(ui::LABEL)
                        .color(t.text)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                ),
        )
        .child(
            text(note)
                .font(ui::CAPTION_LH)
                .color(t.muted)
                .w_full()
                .wrap(),
        )
}
