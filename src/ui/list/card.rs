//! The wallet card, in its two forms: tappable while browsing, and the reorder-mode card whose
//! grip the sortable list owns.

use rune::tok::motion;
use rune::{El, col, el, row, text};

use crate::app::State;
use crate::model;
use crate::model::Wallet;
use crate::t;
use crate::theme::{metrics, AppTheme};
use crate::ui::{self, icons};

/// A wallet while browsing: the whole card opens it, and the reorder controls are absent.
pub(super) fn open_card(t: &AppTheme, wallet: &Wallet) -> El {
    let address = wallet.address.clone();
    watch(
        wallet,
        ui::tap_card(
            t,
            &format!("wallet/{}", wallet.address),
            wallet.name.clone(),
            move |s: &mut State| s.open_wallet_by_address(&address),
        )
        .child(wallet_body(t, wallet, false, false)),
    )
}

/// Reports when this card is on screen. That report is what makes the list read balances
/// lazily: a wallet below the fold is never asked for until it is scrolled into view, and the
/// reorder card reports the same way so the numbers stay live while rows are dragged.
fn watch(wallet: &Wallet, card: El) -> El {
    let address = wallet.address.clone();
    card.on_visible(move |s: &mut State, on, tx| s.card_visible(&address, on, tx))
}

/// A wallet in reorder mode: the card no longer opens the wallet; the sortable slot owns the
/// drag. The grip is drawn only when the full list is shown (a filtered list cannot be dragged).
pub(super) fn edit_card(t: &AppTheme, wallet: &Wallet, draggable: bool) -> El {
    watch(
        wallet,
        ui::card(t)
            .key(format!("wallet/{}", wallet.address))
            .child(wallet_body(t, wallet, true, draggable)),
    )
}

fn wallet_body(t: &AppTheme, wallet: &Wallet, editing: bool, draggable: bool) -> El {
    let right = col()
        .items_end()
        .gap(metrics::PAD)
        .child(
            text(
                model::format_amount(
                    wallet.balance(model::Asset::Usdt),
                    model::Asset::Usdt.decimals(),
                    model::Asset::Usdt.display_frac(),
                ) + " USDT",
            )
            .font(ui::CAPTION)
            .color(t.muted),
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
        .gap(metrics::PAD)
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

    let mut line = row().w_full().gap(metrics::PAD).center_y();
    if draggable {
        line = line.child(icons::grip(14.0, t.line_strong));
    }
    line = line.child(middle).child(right);
    if editing {
        line = line.child(move_top_button(t, &wallet.address));
    }
    line
}

/// The convenience shortcut: move this wallet to the first slot, no pin flag and no pin time.
fn move_top_button(t: &AppTheme, address: &str) -> El {
    let target = address.to_string();
    let label = t!("list.move_top");
    el()
        .key(format!("wallet/{address}/top"))
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .size(30.0, 30.0)
        .radius(15.0)
        .center()
        .hover(t.surface_2)
        .press(t.line_strong)
        .motion(motion::SNAPPY)
        .on_press(move |s: &mut State| s.move_wallet_to_top(&target))
        .child(icons::move_top(15.0, t.faint))
}
