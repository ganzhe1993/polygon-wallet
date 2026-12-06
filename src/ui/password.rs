//! Change the app-wide password.
//!
//! The current password is typed again and checked against the master record in Cloudflare, so
//! an unlocked window is not enough to replace it. The worker re-seals that one 32-byte master
//! and updates the vault; no wallet key is downloaded, re-encrypted or re-uploaded, because the
//! master seals every wallet key and does not change. Backups made earlier keep the password
//! they were exported with, because a backup has to be self-contained on another device.

use rune::{El, col, text};

use crate::app::{MIN_PASSWORD, State};
use crate::i18n;
use crate::t;
use crate::theme::AppTheme;
use crate::ui::{self, icons};

pub fn password(s: &State, t: &AppTheme) -> El {
    let k = crate::theme::kit(t.dark);
    let top = ui::header(
        t,
        t!("password.change_title"),
        !s.password_form.working,
        None,
    );
    let mut items: Vec<El> = Vec::new();

    items.push(
        text(t!("password.change_body"))
            .font(ui::BODY_LH)
            .color(t.muted)
            .w_full()
            .wrap(),
    );

    items.push(
        ui::card(t)
            .gap(14.0)
            .child(ui::labelled(
                &k,
                t!("password.old"),
                ui::input(
                    &k,
                    "password/current",
                    &s.password_form.current,
                    |s: &mut State| &mut s.password_form.current,
                    t!("password.placeholder"),
                    true,
                ),
            ))
            .child(ui::labelled(
                &k,
                t!("password.label"),
                ui::input(
                    &k,
                    "password/new",
                    &s.password_form.new,
                    |s: &mut State| &mut s.password_form.new,
                    t!("password.new_placeholder"),
                    true,
                ),
            ))
            .child(ui::labelled(
                &k,
                t!("password.confirm"),
                ui::input(
                    &k,
                    "password/confirm",
                    &s.password_form.confirm,
                    |s: &mut State| &mut s.password_form.confirm,
                    t!("password.placeholder"),
                    true,
                ),
            ))
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .child(
                        text(i18n::tf(
                            "password.rule",
                            &[("n", &MIN_PASSWORD.to_string())],
                        ))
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

    let valid = !s.password_form.working
        && !s.password_form.current.text.is_empty()
        && s.password_form.new.text.chars().count() >= MIN_PASSWORD
        && s.password_form.new.text == s.password_form.confirm.text
        && s.vault.is_some();
    items.push(ui::footer([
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
        ui::secondary(t, t!("common.cancel"), "password/cancel", |s: &mut State| {
            s.back()
        }),
    ]));

    ui::screen(s, "password", t, top, ui::body(items), None)
}