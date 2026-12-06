//! Set or change the app-wide password.
//!
//! One password protects every wallet: it opens the master key that seals each private key, and
//! it is the password of the standard keystore backup. The setup mode also upgrades wallets that
//! were created before the password model existed; change mode only re-seals the master, so
//! existing wallets stay readable and backups made earlier keep their old password.

use rune::{El, col, text};

use crate::app::{MIN_PASSWORD, PasswordMode, State};
use crate::i18n;
use crate::t;
use crate::theme::AppTheme;
use crate::ui::{self, icons};

pub fn password(s: &State, t: &AppTheme) -> El {
    let k = crate::theme::kit(t.dark);
    let mode = s.password_form.mode;
    let title = match mode {
        PasswordMode::Set => t!("password.set_title"),
        PasswordMode::Change => t!("password.change_title"),
    };
    let top = ui::header(t, title, !s.password_form.working, None);
    let mut items: Vec<El> = Vec::new();

    items.push(
        text(match mode {
            PasswordMode::Set => t!("password.set_body"),
            PasswordMode::Change => t!("password.change_body"),
        })
        .font(ui::BODY_LH)
        .color(t.muted)
        .w_full()
        .wrap(),
    );

    let mut card = ui::card(t).gap(14.0);
    if mode == PasswordMode::Change {
        card = card.child(ui::labelled(
            &k,
            t!("password.old"),
            ui::input(
                &k,
                "password/old",
                &s.password_form.old,
                |s: &mut State| &mut s.password_form.old,
                t!("password.placeholder"),
                true,
            ),
        ));
    }
    card = card
        .child(ui::labelled(
            &k,
            t!("password.label"),
            ui::input(
                &k,
                "password/new",
                &s.password_form.new,
                |s: &mut State| &mut s.password_form.new,
                if mode == PasswordMode::Set {
                    t!("password.new_placeholder")
                } else {
                    t!("password.placeholder")
                },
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
        );
    items.push(card);

    items.push(ui::notice(
        t,
        icons::alert(15.0, t.warn),
        match mode {
            PasswordMode::Set => t!("create.password_warning"),
            PasswordMode::Change => t!("password.change_note"),
        },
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
        && s.password_form.new.text.chars().count() >= MIN_PASSWORD
        && s.password_form.new.text == s.password_form.confirm.text
        && (mode == PasswordMode::Set || !s.password_form.old.text.is_empty())
        && s.vault.is_some();
    items.push(ui::footer([
        ui::primary(
            t,
            if s.password_form.working {
                t!("common.working")
            } else if mode == PasswordMode::Set {
                t!("password.set_action")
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
