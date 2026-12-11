//! Application settings: appearance, language, the bottom-bar block, the cloud ids, the app
//! password, and about. Wallet records are managed from the wallet detail page.

use rune::{Align, El, col, el, row, text};
use rune_kit::{Kit, SegmentedControl, Slider};

use crate::app::{LayoutField, State};
use crate::i18n::{self, NATIVE_NAMES};
use crate::model;
use crate::t;
use crate::theme::{metrics, AppTheme};
use crate::ui;

const STEP: f32 = 1.0;

pub fn app_settings(s: &State, t: &AppTheme) -> El {
    let k = crate::theme::kit(t.dark);
    let mut items: Vec<El> = Vec::new();

    // --- appearance: follow the host, or pin a palette. A segment is one tap and shows the
    // current choice; `view` re-derives the theme from `State::appearance` every frame, so the
    // whole window repaints in the new palette without a restart.
    items.push(ui::section(t, t!("as.appearance")));
    items.push(
        ui::card(t).key("as/appearance").child(
            SegmentedControl::new(
                &[
                    t!("as.appearance_system"),
                    t!("as.appearance_light"),
                    t!("as.appearance_dark"),
                ],
                Some(s.appearance.index()),
            )
            .label(t!("as.appearance"))
            .width(None)
            .on_pick(|s: &mut State, picked, _tx| s.set_appearance(picked))
            .build(&k),
        ),
    );

    // --- language: a 3 × 3 grid of equal cells, one row of three per line
    items.push(ui::section(t, t!("as.language")));
    let mut languages = col()
        .key("as/languages")
        .role("radiogroup")
        .label(t!("as.language"))
        .w_full()
        .gap(metrics::PAD);
    for (line, chunk) in NATIVE_NAMES.chunks(3).enumerate() {
        let mut cells = row().w_full().gap(metrics::PAD);
        for (column, native) in chunk.iter().enumerate() {
            let index = line * 3 + column;
            let selected = s.locale == index;
            cells = cells.child(
                row()
                    .key(format!("as/lang/{index}"))
                    .role("radio")
                    .label(*native)
                    .checked(selected)
                    .focusable(true)
                    .grow(1.0)
                    .min_w(0.0)
                    .h(38.0)
                    .px(metrics::PAD)
                    .center()
                    .radius(10.0)
                    .fill(if selected { t.brand_soft } else { t.surface_2 })
                    .border(1.0, if selected { t.brand } else { t.line })
                    .hover(if selected { t.brand_soft } else { t.line })
                    .motion(rune::tok::motion::SNAPPY)
                    .on_press(move |s: &mut State| s.set_locale(index))
                    .child(
                        text((*native).to_string())
                            .font(ui::LABEL)
                            .color(if selected { t.brand } else { t.muted })
                            .w_full()
                            .align(Align::Center)
                            .truncate(),
                    ),
            );
        }
        languages = languages.child(cells);
    }
    items.push(ui::card(t).gap(0.0).child(languages));

    // --- interface: the bottom menu's height and content position, adjusted in place. A phone
    // owns the bar's edges, so it is the only target that shows the block; a desktop window lays
    // the same bar out inside its fixed frame, where the knobs would have nothing left to tune.
    if ui::PHONE {
        items.push(ui::section(t, t!("ui.title")));
        items.push(
            ui::card(t)
                .gap(metrics::PAD)
                .child(field_row(s, t, &k, LayoutField::BottomHeight))
                .child(ui::divider(t))
                .child(field_row(s, t, &k, LayoutField::BottomOffset)),
        );
    }

    // --- cloud: the database this device reads and writes directly
    items.push(ui::section(t, t!("cloud.title")));
    items.push(
        ui::card(t)
            .key("as/cloud")
            .gap(0.0)
            .child(kv_row(t, "as/cloud-account", t!("cloud.account"), &s.cf_account))
            .child(ui::divider(t))
            .child(db_row(
                t,
                "as/cloud-database",
                t!("cloud.database"),
                &s.cf_database,
            )),
    );

    // --- security: the one app-wide password. It is never shown again: changing it asks for
    // the current one, and the screen has no path that reads it back out of the vault.
    items.push(ui::section(t, t!("as.security")));
    items.push(ui::card(t).gap(0.0).child(ui::nav_row_tx(
        t,
        "as/password",
        t!("as.app_password"),
        None,
        |s: &mut State, _tx: &mut rune::Tx| s.open_password_change(),
    )));

    // --- about
    items.push(ui::section(t, t!("as.about")));
    items.push(
        ui::card(t)
            .key("as/about")
            .gap(metrics::PAD)
            .child(
                row()
                    .w_full()
                    .gap(metrics::PAD)
                    .center_y()
                    .flex_wrap()
                    .child(text(t!("app.name")).font(ui::BODY).color(t.text))
                    .child(el().grow(1.0))
                    .child(
                        text(i18n::tf("as.version", &[("version", model::APP_VERSION)]))
                            .font(ui::CAPTION)
                            .color(t.muted),
                    ),
            )
            .child(ui::divider(t))
            .child(ui::nav_row_tx(
                t,
                "as/guide",
                t!("as.guide"),
                None,
                |s: &mut State, _tx: &mut rune::Tx| s.open_guide(),
            )),
    );

    ui::screen(s, "app-settings", t, el(), ui::body(items), None)
}

/// The database row: the fixed name Cloudflare files it under, then the id it answers to.
/// The name is what the dashboard shows, so it goes first; the id is the part that is unique
/// per account and is cut in the middle, keeping both ends recognisable.
fn db_row(t: &AppTheme, key: &str, label: impl Into<String>, id: &str) -> El {
    row()
        .key(key)
        .w_full()
        .min_h(46.0)
        .gap(metrics::PAD)
        .center_y()
        .child(
            text(label.into())
                .font(ui::BODY)
                .color(t.text)
                .grow(1.0),
        )
        .child(
            row()
                .shrink()
                .min_w(0.0)
                .gap(metrics::PAD)
                .center_y()
                .child(
                    text(model::DATABASE_NAME.to_string())
                        .font(ui::MONO)
                        .color(t.text),
                )
                .child(
                    text(if id.is_empty() {
                        "—".to_string()
                    } else {
                        id.to_string()
                    })
                    .font(ui::MONO)
                    .color(t.muted)
                    .truncate_middle()
                    .min_w(0.0),
                ),
        )
}

/// One read-only cloud fact: the account and the database id. Neither is secret.
fn kv_row(t: &AppTheme, key: &str, label: impl Into<String>, value: &str) -> El {
    row()
        .key(key)
        .w_full()
        .min_h(46.0)
        .gap(metrics::PAD)
        .center_y()
        .child(
            text(label.into())
                .font(ui::BODY)
                .color(t.text)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            text(if value.is_empty() {
                "—".to_string()
            } else {
                value.to_string()
            })
            .font(ui::MONO)
            .color(t.muted)
            .max_w(186.0)
            .truncate_middle(),
        )
}

fn field_row(s: &State, t: &AppTheme, k: &Kit, field: LayoutField) -> El {
    let value = field.value(&s.layout);
    let label = i18n::t(field.label_key());
    col()
        .w_full()
        .gap(metrics::PAD)
        .child(text(label).font(ui::LABEL).color(t.text).w_full().wrap())
        .child(
            row()
                .w_full()
                .h(40.0)
                .gap(metrics::PAD)
                .center_y()
                .child(step_button(t, field, -STEP, "ui.decrease", "−"))
                .child(
                    Slider::new(format!("{}/slider", field.key()), value)
                        .range(field.range())
                        .step(STEP)
                        .label(label)
                        .hide_label()
                        .value_text(i18n::tf("ui.px", &[("n", &format!("{value:.0}"))]))
                        .on_change(move |s: &mut State, value, done| {
                            s.set_layout(field, value);
                            if done {
                                s.persist_prefs();
                            }
                        })
                        .build(k)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(step_button(t, field, STEP, "ui.increase", "+"))
                .child(
                    text(i18n::tf("ui.px", &[("n", &format!("{value:.0}"))]))
                        .font(ui::LABEL)
                        .color(t.muted)
                        .w(44.0),
                ),
        )
}

fn step_button(
    t: &AppTheme,
    field: LayoutField,
    delta: f32,
    label_key: &'static str,
    glyph: &'static str,
) -> El {
    row()
        .key(format!(
            "{}/{}",
            field.key(),
            if delta < 0.0 { "minus" } else { "plus" }
        ))
        .role("button")
        .label(i18n::t(label_key))
        .focusable(true)
        .size(32.0, 32.0)
        .center()
        .radius(8.0)
        .border(1.0, t.line_strong)
        .motion(rune::tok::motion::SNAPPY)
        .on_press(move |s: &mut State| {
            s.set_layout(field, field.value(&s.layout) + delta);
            s.persist_prefs();
        })
        .child(text(glyph).font(ui::BODY).color(t.text))
}
