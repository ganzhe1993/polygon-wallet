//! The first-launch gate: the app password and the Cloudflare token.
//!
//! Neither step can be skipped. Without the password the sealed rows in Cloudflare cannot be
//! opened; without the token they cannot be reached. Both are written to the system vault only
//! after the worker has proved them, and the password is asked to be written down first: it is
//! the one secret this app cannot reset.

use rune::{El, col, el, row, text};

use crate::app::{MIN_PASSWORD, SetupStep, State};
use crate::i18n;
use crate::t;
use crate::theme::AppTheme;
use crate::ui::{self, icons};

const STEPS: usize = 2;

pub fn setup(s: &State, t: &AppTheme) -> El {
    let k = crate::theme::kit(t.dark);
    let step = s.setup.step;
    let trailing = Some(
        text(i18n::tf(
            "create.step",
            &[
                ("current", &step.number().to_string()),
                ("total", &STEPS.to_string()),
            ],
        ))
        .font(ui::CAPTION)
        .color(t.faint),
    );
    let header = ui::header(t, t!("setup.title"), false, trailing);
    let mut items: Vec<El> = Vec::new();
    items.push(step_track(t, step.number()));

    match step {
        SetupStep::Password => {
            items.push(step_head(
                t,
                t!("setup.password_title"),
                t!("setup.password_body"),
            ));
            items.push(
                ui::card(t)
                    .gap(14.0)
                    .child(ui::labelled(
                        &k,
                        t!("password.label"),
                        ui::input(
                            &k,
                            "setup/password",
                            &s.setup.password,
                            |s: &mut State| &mut s.setup.password,
                            t!("password.new_placeholder"),
                            true,
                        ),
                    ))
                    .child(ui::labelled(
                        &k,
                        t!("password.confirm"),
                        ui::input(
                            &k,
                            "setup/password-confirm",
                            &s.setup.confirm,
                            |s: &mut State| &mut s.setup.confirm,
                            t!("password.placeholder"),
                            true,
                        ),
                    ))
                    .child(
                        text(i18n::tf(
                            "password.rule",
                            &[("n", &MIN_PASSWORD.to_string())],
                        ))
                        .font(ui::CAPTION_LH)
                        .color(t.faint)
                        .w_full()
                        .wrap(),
                    ),
            );
            items.push(ui::notice(
                t,
                icons::alert(15.0, t.warn),
                t!("setup.warning"),
            ));
            items.push(ack_row(s, t));
            if let Some(error) = s.setup.error {
                items.push(error_text(t, error));
            }
            items.push(ui::footer([ui::primary(
                t,
                t!("common.next"),
                "setup/next",
                true,
                |s: &mut State| s.setup_next(),
            )]));
        }
        SetupStep::Cloud => {
            items.push(step_head(
                t,
                t!("setup.cloud_title"),
                t!("setup.cloud_body"),
            ));
            // The account id is part of every D1 route, but the token usually names its one
            // account; the second field is the fallback when it cannot (see `State::setup_begin`).
            let mut cloud = ui::card(t).gap(14.0).child(ui::labelled(
                &k,
                t!("setup.token_label"),
                ui::input(
                    &k,
                    "setup/token",
                    &s.setup.token,
                    |s: &mut State| &mut s.setup.token,
                    t!("setup.token_placeholder"),
                    true,
                ),
            ));
            if s.setup.show_account {
                cloud = cloud.child(ui::labelled(
                    &k,
                    t!("setup.account_label"),
                    ui::input(
                        &k,
                        "setup/account",
                        &s.setup.account,
                        |s: &mut State| &mut s.setup.account,
                        t!("setup.account_placeholder"),
                        false,
                    ),
                ));
            }
            items.push(cloud);
            items.push(ui::notice(
                t,
                icons::shield(15.0, t.muted),
                t!("setup.cloud_note"),
            ));
            if let Some(error) = s.setup.error {
                items.push(error_text(t, error));
            }
            items.push(ui::footer([
                ui::primary(
                    t,
                    if s.setup.working {
                        t!("common.working")
                    } else {
                        t!("setup.connect")
                    },
                    "setup/connect",
                    !s.setup.working,
                    |s: &mut State| s.setup_next(),
                ),
                ui::secondary(t, t!("common.back"), "setup/back", |s: &mut State| {
                    s.setup_back()
                }),
            ]));
        }
    }

    ui::gate_screen("setup", t, header, ui::body(items), None)
}

fn ack_row(s: &State, t: &AppTheme) -> El {
    let checked = s.setup.saved;
    row()
        .key("setup/saved")
        .role("checkbox")
        .label(t!("setup.saved_ack"))
        .checked(checked)
        .focusable(true)
        .w_full()
        .gap(10.0)
        .items_start()
        .on_press(|s: &mut State| s.toggle_saved())
        .child(
            el().size(20.0, 20.0)
                .radius(6.0)
                .center()
                .fill(if checked { t.brand } else { t.surface_2 })
                .border(1.0, if checked { t.brand } else { t.line_strong })
                .child(if checked {
                    icons::check(13.0, t.bg)
                } else {
                    el()
                }),
        )
        .child(
            text(t!("setup.saved_ack"))
                .font(ui::CAPTION_LH)
                .color(t.text)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
}

fn step_track(t: &AppTheme, number: usize) -> El {
    let mut track = row().key("setup/track").w_full().gap(6.0).pb(2.0);
    for i in 1..=STEPS {
        let filled = i <= number;
        track = track.child(el().h(3.0).grow(1.0).radius(2.0).fill(if filled {
            t.brand
        } else {
            t.line_strong
        }));
    }
    track
}

fn step_head(t: &AppTheme, title: &'static str, body: &'static str) -> El {
    col()
        .w_full()
        .gap(6.0)
        .pt(4.0)
        .child(text(title).font(ui::TITLE).color(t.text).w_full().wrap())
        .child(text(body).font(ui::BODY_LH).color(t.muted).w_full().wrap())
}

fn error_text(t: &AppTheme, key: &'static str) -> El {
    text(i18n::t(key))
        .font(ui::CAPTION_LH)
        .color(t.danger)
        .w_full()
        .wrap()
}