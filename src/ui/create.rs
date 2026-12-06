//! Create wizard: one key, created in the operating system's key vault.

use rune::{Align, El, col, el, row, text};

use crate::app::{CreateStep, MIN_PASSWORD, Phase, State};
use crate::i18n;
use crate::t;
use crate::theme::AppTheme;
use crate::ui::{self, icons};

const STEPS: usize = 3;

pub fn create(s: &State, t: &AppTheme) -> El {
    let k = crate::theme::kit(t.dark);
    let step = s.create.step;
    let title = if step == CreateStep::Done {
        t!("create.done_title")
    } else {
        t!("create.title")
    };
    let numbered = matches!(
        step,
        CreateStep::Name | CreateStep::Password | CreateStep::Vault
    );
    let trailing = if numbered {
        Some(
            text(i18n::tf(
                "create.step",
                &[
                    ("current", &step.number().to_string()),
                    ("total", &STEPS.to_string()),
                ],
            ))
            .font(ui::CAPTION)
            .color(t.faint),
        )
    } else {
        None
    };
    // Once the wallet exists there is nothing to go back to, so the chevron goes too. While
    // the key worker runs, leaving would orphan the record it is about to store.
    let busy = step == CreateStep::Progress && s.create.created.is_none();
    let header = ui::header(
        t,
        title,
        !matches!(step, CreateStep::Done) && !busy,
        trailing,
    );

    let mut items: Vec<El> = Vec::new();
    if numbered {
        items.push(step_track(t, step.number()));
    }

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
        CreateStep::Password => {
            items.push(step_head(
                t,
                t!("create.password_title"),
                t!("create.password_body"),
            ));
            items.push(
                ui::card(t)
                    .gap(14.0)
                    .child(ui::labelled(
                        &k,
                        t!("password.label"),
                        ui::input(
                            &k,
                            "create/password",
                            &s.create.password,
                            |s: &mut State| &mut s.create.password,
                            t!("password.new_placeholder"),
                            true,
                        ),
                    ))
                    .child(ui::labelled(
                        &k,
                        t!("password.confirm"),
                        ui::input(
                            &k,
                            "create/password-confirm",
                            &s.create.confirm,
                            |s: &mut State| &mut s.create.confirm,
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
                t!("create.password_warning"),
            ));
            items.push(error_text(t, s.create.error));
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
                t!("create.vault_action"),
                "create/next",
                s.vault.is_some(),
                |s: &mut State| s.create_next(),
            )]))
        }
        CreateStep::Progress => {
            items.push(step_head(
                t,
                t!("create.progress_title"),
                t!("create.progress_body"),
            ));
            let phases = [t!("create.phase_key"), t!("create.phase_address")];
            for (i, label) in phases.iter().enumerate() {
                items.push(phase_row(t, i, label, s.create.phases[i]));
            }
            items.push(error_text(t, s.create.error));
            Some(ui::footer([ui::primary(
                t,
                t!("common.next"),
                "create/next",
                s.create.created.is_some(),
                |s: &mut State| s.create_next(),
            )]))
        }
        CreateStep::Done => {
            items.push(
                col()
                    .w_full()
                    .gap(12.0)
                    .items_center()
                    .pt(20.0)
                    .child(
                        el().size(68.0, 68.0)
                            .radius(34.0)
                            .center()
                            .fill(t.brand_soft)
                            .child(icons::check(30.0, t.brand)),
                    )
                    .child(
                        text(t!("create.done_title"))
                            .font(ui::TITLE)
                            .color(t.text)
                            .align(Align::Center),
                    )
                    .child(
                        text(i18n::tf(
                            "create.done_body",
                            &[("name", s.create.name.text.trim())],
                        ))
                        .font(ui::BODY_LH)
                        .color(t.muted)
                        .w_full()
                        .wrap()
                        .align(Align::Center),
                    ),
            );
            // What was made, in the same rows the wallet detail shows.
            items.push(
                ui::card(t)
                    .pt(16.0)
                    .child(info_row(t, t!("as.network"), s.network.label().to_string()))
                    .child(ui::divider(t))
                    .child(info_row(
                        t,
                        t!("as.key_store"),
                        t!("as.key_store_value").to_string(),
                    )),
            );
            Some(ui::footer([
                ui::primary(
                    t,
                    t!("create.open"),
                    "create/open",
                    true,
                    |s: &mut State| s.create_next(),
                ),
                ui::secondary(
                    t,
                    t!("create.wallets"),
                    "create/wallets",
                    |s: &mut State| s.create_to_list(),
                ),
            ]))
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

/// A label on the left, a value on the right. Shared by the wizard's summary cards.
fn info_row(t: &AppTheme, label: &'static str, value: String) -> El {
    row()
        .w_full()
        .h(30.0)
        .center_y()
        .child(
            text(label)
                .font(ui::BODY)
                .color(t.muted)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(text(value).font(ui::LABEL).color(t.text).truncate())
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

fn phase_row(t: &AppTheme, index: usize, label: &str, phase: Phase) -> El {
    let color = if phase == Phase::Pending {
        t.faint
    } else {
        t.text
    };
    let dot = match phase {
        Phase::Done => el()
            .size(22.0, 22.0)
            .radius(11.0)
            .center()
            .fill(t.ok.alpha(0.15))
            .child(icons::check(14.0, t.ok)),
        Phase::Active => el()
            .size(22.0, 22.0)
            .radius(11.0)
            .center()
            .fill(t.brand_soft)
            .child(el().size(8.0, 8.0).radius(4.0).fill(t.brand)),
        Phase::Pending => el()
            .size(22.0, 22.0)
            .radius(11.0)
            .border(1.5, t.line_strong),
    };
    let state = match phase {
        Phase::Done => t!("common.done"),
        Phase::Active => t!("common.working"),
        Phase::Pending => t!("create.phase_pending"),
    };
    row()
        .key(format!("create/phase/{index}"))
        .w_full()
        .h(44.0)
        .gap(10.0)
        .center_y()
        .child(dot)
        .child(
            text(label.to_string())
                .font(ui::BODY)
                .color(color)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
        .child(text(state).font(ui::CAPTION).color(t.faint))
}
