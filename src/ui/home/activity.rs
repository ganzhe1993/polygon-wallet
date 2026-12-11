use rune::{Align, El, GrowthSpec, TextStyle, col, el, row, text};
use crate::app::{State};
use crate::i18n;
use crate::model::{self};
use crate::t;
use crate::theme::{AppTheme, metrics};
use crate::ui::{self, icons};
use super::detail::signed_amount;

/// The Activity heading, with "See all" once there is something to expand.
pub(super) fn activity_header(t: &AppTheme, show_all: bool) -> El {
    let action = show_all.then(|| {
        row()
            .key("home/activity-all")
            .role("button")
            .label(t!("home.activity_all"))
            .focusable(true)
            .h(26.0)
            .px(metrics::PAD)
            .center()
            .radius(8.0)
            .hover(t.surface_2)
            .motion(rune::tok::motion::SNAPPY)
            .on_press(|s: &mut State| s.open_history())
            .child(
                text(t!("home.activity_all"))
                    .font(ui::CAPTION)
                    .color(t.brand),
            )
    });
    ui::section_row(t, t!("home.activity"), action)
}

fn home_tx_key(transfer: &model::Transfer) -> String {
    format!(
        "home/tx/{}-{}-{}-{}-{}",
        transfer.hash,
        transfer.asset.index(),
        transfer.incoming as u8,
        transfer.counterparty,
        transfer.amount
    )
}

/// Stable identity for a row in the virtual history list. A transaction can carry more than one
/// transfer, so the hash alone is not unique.
fn history_tx_key(transfer: &model::Transfer) -> String {
    format!(
        "history/tx/{}-{}-{}-{}-{}",
        transfer.hash,
        transfer.asset.index(),
        transfer.incoming as u8,
        transfer.counterparty,
        transfer.amount
    )
}

/// One transfer row, shared by the home preview and the paginated history. Tapping it opens the
/// detail dialog; the row carries the accessible label and the button role for that.
fn tx_row(
    t: &AppTheme,
    transfer: &model::Transfer,
    created_at: i64,
    now: i64,
    key: String,
    divided: bool,
    inset: f32,
) -> El {
    let incoming = transfer.incoming;
    let direction = if incoming {
        i18n::t("tx.received")
    } else {
        i18n::t("tx.sent")
    };
    let amount = signed_amount(transfer);
    let party = model::short_address(&transfer.counterparty);
    let label = i18n::tf(
        "tx.row_label",
        &[
            ("direction", direction),
            ("amount", &amount),
            ("party", &party),
        ],
    );
    let detail = transfer.clone();
    let mut line = row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .w_full()
        .h(52.0)
        .gap(metrics::PAD)
        .center_y()
        .hover(t.surface_2)
        .press(t.line)
        .motion(rune::tok::motion::SNAPPY)
        .on_press(move |s: &mut State| s.open_tx_detail(detail.clone()));
    if inset > 0.0 {
        line = line.px(inset);
    }
    if divided {
        line = line.border_sides([1.0, 0.0, 0.0, 0.0], t.line);
    }
    line.child(
        el().size(30.0, 30.0)
            .radius(15.0)
            .center()
            .fill(if incoming {
                t.ok.alpha(0.14)
            } else {
                t.surface_2
            })
            .child(if incoming {
                icons::receive(15.0, t.ok)
            } else {
                icons::send(15.0, t.muted)
            }),
    )
    .child(
        col()
            .gap(metrics::PAD)
            .grow(1.0)
            .min_w(0.0)
            .child(
                text(model::short_address(&transfer.counterparty))
                    .font(ui::LABEL)
                    .color(t.text)
                    .truncate(),
            )
            .child(
                text(model::relative_time(now, transfer.at.max(created_at)))
                    .font(ui::CAPTION)
                    .color(t.faint),
            ),
    )
    .child(
        text(amount)
            .font(TextStyle::new(13.0, 600.0))
            .color(if incoming { t.ok } else { t.text }),
    )
}

pub(super) fn activity_card(t: &AppTheme, transfers: &[model::Transfer], created_at: i64, now: i64) -> El {
    if transfers.is_empty() {
        return ui::card(t).child(
            text(t!("home.empty_activity"))
                .font(ui::CAPTION)
                .color(t.faint)
                .w_full()
                .py(metrics::PAD),
        );
    }
    let mut card = ui::card(t).gap(0.0).py(metrics::PAD);
    for (i, transfer) in transfers.iter().enumerate() {
        if i > 0 {
            card = card.child(ui::divider(t));
        }
        card = card.child(tx_row(
            t,
            transfer,
            created_at,
            now,
            home_tx_key(transfer),
            false,
            0.0,
        ));
    }
    card
}

/// Full, paginated activity for one wallet: newest first, one explorer page at a time.
pub fn history(s: &State, t: &AppTheme) -> El {
    let top = ui::header(t, t!("history.title"), true, None);
    let mut items: Vec<El> = Vec::new();

    if s.history.transfers.is_empty() {
        if s.history.failed {
            items.push(ui::notice(
                t,
                icons::alert(15.0, t.warn),
                t!("history.failed"),
            ));
            items.push(ui::secondary(
                t,
                t!("history.retry"),
                "history/retry",
                |s: &mut State| s.load_history_page(),
            ));
        } else if s.history.loading {
            items.push(pager_note(t, t!("history.loading")));
        } else {
            items.push(ui::empty(
                t,
                icons::refresh(24.0, t.faint),
                t!("history.empty_title"),
                t!("history.empty_body"),
            ));
            // A page can be empty and still have older ones (for example when only one of the
            // two explorer endpoints has data this far back). Do not hide the cursor then.
            if !s.history.done {
                items.push(ui::secondary(
                    t,
                    t!("history.load_more"),
                    "history/load-more",
                    |s: &mut State| s.load_history_page(),
                ));
            }
        }
    } else {
        items.push(history_list(s, t));
        if s.history.failed {
            items.push(ui::notice(
                t,
                icons::alert(15.0, t.warn),
                t!("history.failed"),
            ));
            items.push(ui::secondary(
                t,
                t!("history.retry"),
                "history/retry",
                |s: &mut State| s.load_history_page(),
            ));
        } else if s.history.loading {
            items.push(pager_note(t, t!("history.loading")));
        } else if s.history.done {
            items.push(pager_note(t, t!("history.end")));
        } else {
            items.push(ui::secondary(
                t,
                t!("history.load_more"),
                "history/load-more",
                |s: &mut State| s.load_history_page(),
            ));
        }
    }

    ui::screen(s, "history", t, top, ui::body(items), None)
}

/// A long history is a virtual list inside the body's scroll viewport, so only the mounted rows
/// cost layout and text work however many pages the user loads.
fn history_list(s: &State, t: &AppTheme) -> El {
    let created_at = s.wallet().map(|wallet| wallet.created_at).unwrap_or(0);
    let now = s.now;
    let theme = *t;
    col()
        .key("history/list")
        .w_full()
        .py(metrics::PAD)
        .radius(metrics::CARD_RADIUS)
        .fill(t.surface)
        .border(1.0, t.line)
        .growth(GrowthSpec::default())
        .virtual_rows(
            s.history.transfers.len(),
            52.0,
            |s: &State, i| history_tx_key(&s.history.transfers[i]).into(),
            move |s: &State, i| {
                let transfer = &s.history.transfers[i];
                tx_row(
                    &theme,
                    transfer,
                    created_at,
                    now,
                    history_tx_key(transfer),
                    i > 0,
                    16.0,
                )
            },
        )
}

fn pager_note(t: &AppTheme, label: impl Into<String>) -> El {
    text(label.into())
        .font(ui::CAPTION)
        .color(t.faint)
        .w_full()
        .align(Align::Center)
}
