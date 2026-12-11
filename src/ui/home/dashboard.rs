use rune::{El, col, el, row, text};
use crate::app::State;
use crate::model::Asset;
use crate::t;
use crate::theme::{metrics, AppTheme};
use crate::ui::{self, icons};
use super::activity::{activity_card, activity_header};
use super::balance::*;

/// How many recent transfers the home card previews before "See all" opens the full history.
const HOME_PREVIEW: usize = 5;

/// How many recent transfers the home card previews before "See all" opens the full history.
pub fn home(s: &State, t: &AppTheme) -> El {
    let Some(wallet) = s.wallet() else {
        return ui::screen(
            s,
            "home",
            t,
            el(),
            ui::body([ui::empty(
                t,
                icons::wallet(26.0, t.faint),
                t!("list.empty_title"),
                t!("list.empty_body"),
            )]),
            None,
        );
    };
    let name = wallet.name.clone();

    let mut items: Vec<El> = Vec::new();
    // The name is one row with its own edit button; the rename dialog in `view.rs` is the only
    // place it changes. Tapping the name itself does nothing, so the row cannot be mistaken for
    // a page that opens a wallet settings screen (there is none).
    items.push(
        row()
            .key("home/name")
            .w_full()
            .center_y()
            .gap(metrics::PAD)
            .pt(metrics::PAD)
            .child(
                text(name)
                    .font(ui::HEADING)
                    .color(t.text)
                    .grow(1.0)
                    .truncate(),
            )
            .child(ui::network_pill(t, s.network))
            .child(
                row()
                    .key("home/rename")
                    .role("button")
                    .label(t!("home.edit_name"))
                    .focusable(true)
                    .size(32.0, 32.0)
                    .radius(10.0)
                    .center()
                    .fill(t.surface_2)
                    .border(1.0, t.line)
                    .hover(t.line)
                    .press(t.line_strong)
                    .motion(rune::tok::motion::SNAPPY)
                    .on_press(|s: &mut State| s.begin_rename())
                    .child(icons::edit(16.0, t.muted)),
            ),
    );

    items.push(balance_card(
        t,
        wallet.balance(Asset::Pol),
        wallet.balance(Asset::Usdt),
        wallet.balance(Asset::Usdc),
    ));
    // A wallet this session created has one copy of its key: the sealed cloud row. Say so where
    // the user lands, not on a page they have to find, and let them act on it here.
    if s.backup_prompt
        .as_deref()
        .is_some_and(|address| address.eq_ignore_ascii_case(&wallet.address))
    {
        items.push(backup_prompt_card(t));
    }
    if s.sync_failed {
        items.push(ui::notice(
            t,
            icons::alert(15.0, t.warn),
            t!("home.sync_failed"),
        ));
    }
    items.push(action_row(s, t));
    items.push(
        col()
            .w_full()
            .gap(metrics::PAD)
            .child(activity_header(t, !wallet.transfers.is_empty()))
            .child(activity_card(
                t,
                &wallet.transfers[..wallet.transfers.len().min(HOME_PREVIEW)],
                wallet.created_at,
                s.now,
            )),
    );

    items.push(
        col()
            .w_full()
            .gap(metrics::PAD)
            .child(ui::section(t, t!("home.section_backup")))
            .child(
                ui::card(t)
                    .key("home/backup")
                    .role("button")
                    .label(t!("home.backup_row"))
                    .focusable(true)
                    .hover(t.surface_2)
                    .press(t.line)
                    .motion(rune::tok::motion::SNAPPY)
                    .on_press(|s: &mut State| s.open_backup())
                    .child(
                        row()
                            .w_full()
                            .gap(metrics::PAD)
                            .center_y()
                            .child(
                                el().size(38.0, 38.0)
                                    .radius(12.0)
                                    .center()
                                    .fill(t.brand_soft)
                                    .child(icons::key(19.0, t.brand)),
                            )
                            .child(
                                col()
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .gap(metrics::PAD)
                                    .child(
                                        text(t!("home.backup_row"))
                                            .font(ui::HEADING)
                                            .color(t.text)
                                            .w_full()
                                            .truncate(),
                                    )
                                    .child(
                                        text(t!("home.backup_note"))
                                            .font(ui::CAPTION)
                                            .color(t.muted)
                                            .w_full()
                                            .wrap(),
                                    ),
                            )
                            .child(icons::chevron_right(15.0, t.faint)),
                    ),
            ),
    );
    items.push(
        col()
            .w_full()
            .gap(metrics::PAD)
            .child(ui::section(t, t!("home.section_danger")))
            .child(
                ui::card(t)
                    .gap(metrics::PAD)
                    .child(
                        text(t!("home.remove_note"))
                            .font(ui::CAPTION_LH)
                            .color(t.muted)
                            .w_full()
                            .wrap(),
                    )
                    .child(
                        row()
                            .key("home/remove")
                            .role("button")
                            .label(t!("home.remove"))
                            .focusable(true)
                            .w_full()
                            .h(46.0)
                            .radius(14.0)
                            .center()
                            .gap(metrics::PAD)
                            .fill(t.danger_soft)
                            .hover(t.danger.alpha(0.2))
                            .motion(rune::tok::motion::SNAPPY)
                            .on_press(|s: &mut State| s.open_remove())
                            .child(icons::trash(16.0, t.danger))
                            .child(text(t!("home.remove")).font(ui::LABEL).color(t.danger)),
                    ),
            ),
    );

    ui::screen(s, "home", t, el(), ui::body(items), None)
}
