//! Create wizard: one key, created in the operating system's key vault.

use rune::{El, col, el, row, text};

use crate::app::{CreateStep, State};
use crate::i18n;
use crate::t;
use crate::theme::AppTheme;
use crate::ui::{self, icons};

const STEPS: usize = 2;

pub fn create(s: &State, t: &AppTheme) -> El {
    let k = crate::theme::kit(t.dark);
    let step = s.create.step;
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
    // While the key worker runs, leaving would orphan the record it is about to store.
    let header = ui::header(t, t!("create.title"), !s.create.working, trailing);

    let mut items: Vec<El> = vec![step_track(t, step.number())];

    let footer: Option<El> = match step {
        CreateStep::Name => {
            items.push(step_head(
                t,
                t!("create.name_title"),
                t!("create.name_body"),
            ));
            items.push(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(ui::labelled(
                        &k,
                        t!("create.name_label"),
                        ui::input(
                            &k,
                            "create/name",
                            &s.create.name,
                            |s: &mut State| &mut s.create.name,
                            t!("create.name_placeholder"),
                            false,
                        ),
                    ))
                    .child(error_text(t, s.create.error)),
            );
            Some(ui::footer([ui::primary(
                t,
                t!("common.next"),
                "create/next",
                true,
                |s: &mut State| s.create_next(),
            )]))
        }
        CreateStep::Vault => {
            items.push(step_head(
                t,
                t!("create.vault_title"),
                t!("create.vault_body"),
            ));
            items.push(
                ui::card(t)
                    .gap(12.0)
                    .child(fact_row(
                        t,
                        t!("create.vault_single"),
                        t!("create.vault_single_note"),
                    ))
                    .child(ui::divider(t))
                    .child(fact_row(
                        t,
                        t!("create.vault_store"),
                        t!("create.vault_store_note"),
                    ))
                    .child(ui::divider(t))
                    .child(fact_row(
                        t,
                        t!("create.vault_password"),
                        t!("create.vault_password_note"),
                    )),
            );
            if s.vault.is_none() {
                items.push(ui::notice(
                    t,
                    icons::alert(15.0, t.warn),
                    t!("create.vault_unavailable"),
                ));
            }
            items.push(error_text(t, s.create.error));
            Some(ui::footer([ui::primary(
                t,
                if s.create.working {
                    t!("common.working")
                } else {
                    t!("create.vault_action")
                },
                "create/next",
                s.vault.is_some() && !s.create.working,
                |s: &mut State| s.create_next(),
            )]))
        }
    };

    if let Some(footer) = footer {
        items.push(footer.pt(6.0));
    }
    ui::screen(s, "create", t, header, ui::body(items), None)
}

fn step_track(t: &AppTheme, number: usize) -> El {
    let mut track = row().key("create/track").w_full().gap(6.0).pb(2.0);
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

/// A bold line and one quiet sentence under it, for the key-vault explanation.
fn fact_row(t: &AppTheme, title: &'static str, note: &'static str) -> El {
    col()
        .w_full()
        .gap(3.0)
        .child(text(title).font(ui::LABEL).color(t.text).w_full().wrap())
        .child(
            text(note)
                .font(ui::CAPTION_LH)
                .color(t.muted)
                .w_full()
                .wrap(),
        )
}

fn step_head(t: &AppTheme, title: &'static str, body: &'static str) -> El {
    col()
        .w_full()
        .gap(6.0)
        .pt(4.0)
        .child(text(title).font(ui::TITLE).color(t.text).w_full().wrap())
        .child(text(body).font(ui::BODY_LH).color(t.muted).w_full().wrap())
}

fn error_text(t: &AppTheme, error: Option<&'static str>) -> El {
    match error {
        Some(key) => text(i18n::t(key))
            .font(ui::CAPTION_LH)
            .color(t.danger)
            .w_full()
            .wrap(),
        None => el(),
    }
}

