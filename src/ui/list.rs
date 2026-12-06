//! Wallet list: the public face of each single-key account on this device.

use rune::{El, TextStyle, col, el, row, text};

use crate::app::State;
use crate::i18n;
use crate::model::{self, Wallet};
use crate::t;
use crate::ui::{self, icons};
use crate::{theme::AppTheme, tn};

pub fn list(s: &State, t: &AppTheme) -> El {
    // The wallet count sits on the left of the first row; New hugs the right edge at its own
    // width. The empty list has no note, so a spacer keeps the action on the right.
    let mut actions = row()
        .key("list/actions")
        .w_full()
        .gap(8.0)
        .center_y()
        .pt(6.0);
    actions = if s.wallets.is_empty() {
        actions.child(el().grow(1.0))
    } else {
        actions.child(
            text(tn!("list.count", s.wallets.len()))
                .key("list/count")
                .font(ui::CAPTION_LH)
                .color(t.faint)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
    };
    let actions = actions.child(ui::primary_fit(
        t,
        t!("list.new"),
        "list/new",
        |s: &mut State| s.start_create(),
    ));

    let mut items: Vec<El> = vec![actions];
    // The cloud is the only source of wallets: an unreachable database must not read as "you
    // have no wallets". Loading is a plain line so the empty state does not flash first.
    if let Some(error) = s.cloud_error {
        items.push(
            ui::card(t)
                .key("list/cloud")
                .gap(10.0)
                .child(
                    text(t!("list.cloud_failed"))
                        .font(ui::LABEL)
                        .color(t.text)
                        .w_full()
                        .wrap(),
                )
                .child(
                    text(i18n::t(error))
                        .font(ui::CAPTION_LH)
                        .color(t.muted)
                        .w_full()
                        .wrap(),
                )
                .child(ui::primary(
                    t,
                    t!("common.retry"),
                    "list/cloud-retry",
                    true,
                    |s: &mut State| s.retry_cloud(),
                )),
        );
    } else if s.loading && s.wallets.is_empty() {
        items.push(
            text(t!("list.loading"))
                .key("list/loading")
                .font(ui::CAPTION_LH)
                .color(t.muted)
                .w_full()
                .wrap(),
        );
    }
    // "No wallets yet" is a conclusion, not a placeholder: it waits until the read has actually
    // answered with an empty list. While the read is in flight (or failed) the line or the error
    // card above is the whole answer.
    if s.wallets.is_empty() {
        if s.cloud_error.is_none() && !s.loading {
            items.push(
                ui::empty(
                    t,
                    icons::wallet(26.0, t.brand),
                    t!("list.empty_title"),
                    t!("list.empty_body"),
                )
                .key("list/empty")
                .pt(24.0),
            );
        }
    } else {
        for (index, wallet) in s.wallets.iter().enumerate() {
            items.push(wallet_card(t, index, wallet));
        }
    }

    ui::screen(s, "list", t, el(), ui::body(items), None)
}

fn wallet_card(t: &AppTheme, index: usize, wallet: &Wallet) -> El {
    let label = wallet.name.clone();
    let id = wallet.address.clone();
    let right = col()
        .items_end()
        .gap(3.0)
        .child(
            text(
                model::format_amount(
                    wallet.balance(model::Asset::Pol),
                    model::Asset::Pol.decimals(),
                    model::Asset::Pol.display_frac(),
                ) + " POL",
            )
                .font(TextStyle::new(15.0, 600.0))
                .color(t.text),
        )
        .child(
            text(format!(
                "{} USDC",
                model::format_amount(
                    wallet.balance(model::Asset::Usdc),
                    model::Asset::Usdc.decimals(),
                    model::Asset::Usdc.display_frac(),
                )
            ))
            .font(ui::CAPTION)
            .color(t.muted),
        );

    let middle = col()
        .gap(4.0)
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(wallet.name.clone())
                .font(ui::LABEL)
                .color(t.ok)
                .truncate(),
        )
        .child(
            text(wallet.short_address())
                .font(ui::MONO)
                .color(t.faint)
                .truncate(),
        );

    ui::tap_card(t, &format!("wallet/{id}"), label, move |s: &mut State| {
        s.open_wallet(index)
    })
    .child(
        row()
            .w_full()
            .gap(12.0)
            .center_y()
            .child(middle)
            .child(right),
    )
}
