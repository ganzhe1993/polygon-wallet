//! Change the app-wide password.
//!
//! The current password is typed again and checked against the master record in Cloudflare, so
//! an unlocked window is not enough to replace it. The replacement is generated here, shown once
//! and confirmed by pasting it back, so the user never has to invent one. The worker re-seals
//! that one 32-byte master and updates the vault; no wallet key is downloaded, re-encrypted or
//! re-uploaded, because the master seals every wallet key and does not change. Backups made
//! earlier keep the password they were exported with, because a backup has to be self-contained
//! on another device.

use rune::{El, col, text};

use crate::app::State;
use crate::i18n;
use crate::t;
use crate::theme::{metrics, AppTheme};
use crate::ui::{self, icons};

pub fn password(s: &State, t: &AppTheme) -> El {
    let k = crate::theme::kit(t.dark);
    let top = ui::header(
        t,
        t!("password.change_title"),
        !s.password_form.working,
        None,
    );
    let mut items: Vec<El> = vec![
        text(t!("password.change_body"))
            .font(ui::BODY_LH)
            .color(t.muted)
            .w_full()
            .wrap(),
    ];

    // The one rule the submit button and the fields' Return both obey, so the key can never
    // start the worker while the button it sits under is still disabled.
    let valid = !s.password_form.working
        && !s.password_form.current.text.is_empty()
        && !s.password_form.new.is_empty()
        && s.password_form.new.as_str() == s.password_form.confirm.text.as_str()
        && s.password_form.saved
        && s.vault.is_some();

    items.push(
        ui::card(t)
            .gap(metrics::PAD)
            .child(ui::labelled(
                &k,
                t!("password.old"),
                ui::input_submit(
                    &k,
                    "password/current",
                    &s.password_form.current,
                    |s: &mut State| &mut s.password_form.current,
                    t!("password.placeholder"),
                    true,
                    move |s: &mut State, _: &mut rune::Tx| {
                        if valid {
                            s.password_begin();
                        }
                    },
                ),
            ))
            .child(ui::labelled(
                &k,
                t!("password.label"),
                ui::secret_value(t, "password/new", &s.password_form.new),
            ))
            .child(ui::labelled(
                &k,
                t!("password.confirm"),
                ui::input_submit(
                    &k,
                    "password/confirm",
                    &s.password_form.confirm,
                    |s: &mut State| &mut s.password_form.confirm,
                    t!("password.placeholder"),
                    true,
                    move |s: &mut State, _: &mut rune::Tx| {
                        if valid {
                            s.password_begin();
                        }
                    },
                ),
            ))
            .child(
                col()
                    .w_full()
                    .gap(metrics::PAD)
                    .child(
                        text(t!("password.generated_hint"))
                            .font(ui::CAPTION_LH)
                            .color(t.faint)
                            .w_full()
                            .wrap(),
                    )
                    .child(
                        text(t!("password.scope"))
                            .font(ui::CAPTION_LH)
                            .color(t.faint)
                            .w_full()
                            .wrap(),
                    ),
            ),
    );

    items.push(ui::ack(
        t,
        "password/saved",
        t!("setup.saved_ack"),
        s.password_form.saved,
        |s: &mut State| s.toggle_password_saved(),
    ));

    items.push(ui::notice(
        t,
        icons::alert(15.0, t.warn),
        t!("password.change_note"),
    ));

    if let Some(error) = s.password_form.error {
        items.push(ui::notice(t, icons::alert(15.0, t.warn), i18n::t(error)));
    }
    if s.vault.is_none() {
        items.push(ui::notice(
            t,
            icons::alert(15.0, t.warn),
            t!("create.vault_unavailable"),
        ));
    }

    items.push(ui::actions([
        ui::secondary(t, t!("common.cancel"), "password/cancel", |s: &mut State| {
            s.back()
        }),
        ui::primary(
            t,
            if s.password_form.working {
                t!("common.working")
            } else {
                t!("password.change_action")
            },
            "password/submit",
            valid,
            |s: &mut State| s.password_begin(),
        ),
    ]));

    ui::swipe_back(ui::screen(s, "password", t, top, ui::body(items), None))
}
