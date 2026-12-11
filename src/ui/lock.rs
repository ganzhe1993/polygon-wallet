//! The launch lock: the system gate, or the typed app password when no platform gate exists.
//!
//! `view` returns this screen instead of the current wallet screen, so no card, menu or handler
//! behind it is reachable until the gate passes. Everything here is a pure read of `State`.

use rune::{Align, El, col, text};

use crate::app::{LockStage, State};
use crate::i18n;
use crate::t;
use crate::theme::{metrics, AppTheme};
use crate::ui::{self, icons};

pub fn lock(s: &State, t: &AppTheme) -> El {
    let k = crate::theme::kit(t.dark);
    let method = i18n::t(s.gate.method_key());
    let header = ui::header(t, t!("lock.title"), false, None);
    let mut items: Vec<El> = vec![col()
        .key("lock/glyph")
        .w_full()
        .pt(metrics::PAD)
        .pb(metrics::PAD)
        .center()
        .child(icons::lock_shield(42.0, t.brand))];

    match s.lock.stage {
        LockStage::Checking => {
            items.push(
                text(i18n::tf("lock.checking", &[("method", method)]))
                    .font(ui::BODY_LH)
                    .color(t.muted)
                    .w_full()
                    .wrap()
                    .align(Align::Center),
            );
        }
        LockStage::Denied => {
            items.push(body_text(t, i18n::tf("lock.body", &[("method", method)])));
            if let Some(error) = s.lock.error {
                items.push(ui::notice(t, icons::alert(15.0, t.warn), i18n::t(error)));
            }
            items.push(ui::footer([ui::primary(
                t,
                t!("lock.retry"),
                "lock/retry",
                true,
                |s: &mut State| s.retry_unlock(),
            )]));
        }
        LockStage::NeedsSetup => {
            items.push(
                text(t!("lock.setup_title"))
                    .font(ui::TITLE)
                    .color(t.text)
                    .w_full(),
            );
            items.push(body_text(
                t,
                i18n::tf("lock.setup_body", &[("method", method)]),
            ));
            let mut actions = Vec::new();
            if s.gate.can_open_setup() {
                actions.push(ui::primary(
                    t,
                    t!("lock.open_settings"),
                    "lock/settings",
                    true,
                    |s: &mut State| s.open_gate_settings(),
                ));
            }
            actions.push(ui::secondary(t, t!("lock.retry"), "lock/retry", |s: &mut State| {
                s.retry_unlock()
            }));
            items.push(ui::footer(actions));
            // No password bypass here: NeedsSetup means the OS has the method but the user has
            // not turned it on. Only a platform with no callable method falls back to the typed
            // app password, on the Unsupported branch below.
        }
        LockStage::Unsupported => {
            items.push(body_text(t, t!("lock.unsupported")));
            if s.lock.has_password {
                items.push(password_card(s, t, &k));
            } else {
                items.push(ui::footer([ui::primary(
                    t,
                    t!("lock.first_run"),
                    "lock/continue",
                    true,
                    |s: &mut State| s.continue_to_setup(),
                )]));
            }
        }
        LockStage::Unlocked => {}
    }

    ui::gate_screen("lock", t, header, ui::body(items), None)
}

fn body_text(t: &AppTheme, message: impl Into<String>) -> El {
    text(message.into())
        .font(ui::BODY_LH)
        .color(t.muted)
        .w_full()
        .wrap()
}

fn password_card(s: &State, t: &AppTheme, k: &rune_kit::Kit) -> El {
    let mut card = ui::card(t)
        .gap(metrics::PAD)
        .child(ui::labelled(
            k,
            t!("lock.password_label"),
            ui::input_submit(
                k,
                "lock/password",
                &s.lock.password,
                |s: &mut State| &mut s.lock.password,
                t!("lock.password_placeholder"),
                true,
                |s: &mut State, _: &mut rune::Tx| s.unlock_with_password(),
            ),
        ))
        .child(ui::primary(
            t,
            t!("lock.password_action"),
            "lock/password-action",
            true,
            |s: &mut State| s.unlock_with_password(),
        ));
    if let Some(error) = s.lock.error {
        card = card.child(
            text(i18n::t(error))
                .font(ui::CAPTION)
                .color(t.danger)
                .w_full()
                .wrap(),
        );
    }
    card
}
