use rune::{El, col, el, row, text};
use crate::app::{State};
use crate::model::{self, Asset};
use crate::t;
use crate::theme::{AppTheme, metrics};
use crate::ui::{self, icons};

pub(super) fn balance_card(t: &AppTheme, pol: u128, usdt: u128, usdc: u128) -> El {
    let gradient = crate::theme::brand_gradient(t.dark);
    let ink = rune::Color::WHITE;
    let ink_soft = rune::Color::WHITE.alpha(0.68);
    // The card is the wallet's whole balance: three asset rows, nothing else. The rows are
    // separated by space, not rules — the badges and tickers already divide the column, and a
    // hairline on the saturated gradient reads as noise. The address and its copy control live
    // on Receive, and opening a wallet already refreshes these numbers.
    col()
        .key("home/balance")
        .w_full()
        .padding(metrics::PAD)
        .radius(22.0)
        .fill(gradient[0])
        .border(1.0, rune::Color::WHITE.alpha(0.12))
        .shadow(14.0, 30.0, t.shadow)
        .child(asset_row(Asset::Pol, pol, ink, ink_soft))
        .child(asset_row(Asset::Usdt, usdt, ink, ink_soft))
        .child(asset_row(Asset::Usdc, usdc, ink, ink_soft))
}

/// One asset's line on the balance card: its badge and ticker on the left, the amount and unit
/// aligned to the right edge so the three rows read as one column.
pub(super) fn asset_row(asset: Asset, raw: u128, ink: rune::Color, ink_soft: rune::Color) -> El {
    row()
        .w_full()
        .gap(metrics::PAD)
        .center_y()
        .py(metrics::PAD)
        .child(
            el().size(38.0, 38.0)
                .radius(12.0)
                .center()
                .fill(ink.alpha(0.14))
                .child(icons::asset_mark(asset, ink)),
        )
        .child(
            text(asset.symbol())
                .font(ui::HEADING)
                .color(ink)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            row()
                .gap(metrics::PAD)
                .center_y()
                .child(
                    text(model::format_amount(
                        raw,
                        asset.decimals(),
                        asset.display_frac(),
                    ))
                    .key(match asset {
                        Asset::Pol => "home/pol",
                        Asset::Usdt => "home/usdt",
                        Asset::Usdc => "home/usdc",
                    })
                    .font(ui::AMOUNT)
                    .color(ink),
                )
                .child(text(asset.symbol()).font(ui::MICRO).color(ink_soft)),
        )
}

/// The post-create nudge: the cloud row is the private key's only copy until the user exports
/// one, so the two ways onward are right here — back it up, or leave it for later and use the
/// Backup section below.
pub(super) fn backup_prompt_card(t: &AppTheme) -> El {
    col()
        .key("home/backup-prompt")
        .w_full()
        .gap(metrics::PAD)
        .padding(metrics::PAD)
        .radius(metrics::CARD_RADIUS)
        .fill(t.warn_soft)
        .child(
            row()
                .w_full()
                .gap(metrics::PAD)
                .items_start()
                .child(icons::alert(15.0, t.warn))
                .child(
                    text(t!("home.backup_prompt"))
                        .font(ui::CAPTION_LH)
                        .color(t.text)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                ),
        )
        // The pair is a choice, not a hierarchy: Later stays on the left so the way out is
        // where a reader expects it, and Back up takes the right-hand share.
        .child(ui::button_row([
            ui::secondary(
                t,
                t!("common.later"),
                "home/backup-prompt-later",
                |s: &mut State| s.dismiss_backup_prompt(),
            ),
            ui::primary(
                t,
                t!("home.backup_prompt_action"),
                "home/backup-prompt-open",
                true,
                |s: &mut State| s.open_backup(),
            ),
        ]))
}

pub(super) fn action_row(_s: &State, t: &AppTheme) -> El {
    row()
        .w_full()
        .gap(metrics::PAD)
        .child(
            row()
                .key("home/receive")
                .role("button")
                .label(t!("home.receive"))
                .focusable(true)
                .grow(1.0)
                .h(50.0)
                .radius(15.0)
                .center()
                .gap(metrics::PAD)
                .fill(t.surface)
                .border(1.0, t.line_strong)
                .hover(t.surface_2)
                .press(t.line)
                .motion(rune::tok::motion::SNAPPY)
                .on_press(|s: &mut State| s.open_receive())
                .child(icons::receive(17.0, t.text))
                .child(text(t!("home.receive")).font(ui::LABEL).color(t.text)),
        )
        .child(
            row()
                .key("home/send")
                .role("button")
                .label(t!("home.send"))
                .focusable(true)
                .grow(1.0)
                .h(50.0)
                .radius(15.0)
                .center()
                .gap(metrics::PAD)
                .fill(t.brand)
                .hover(ui::lighten(t.brand, t.dark))
                .press_scale(0.985)
                .motion(rune::tok::motion::SNAPPY)
                .on_press(|s: &mut State| s.open_send())
                .child(icons::send(17.0, t.on_brand))
                .child(text(t!("home.send")).font(ui::LABEL).color(t.on_brand)),
        )
}
