//! Wallet list: the public face of each single-key account on this device.

use rune::{Align, El, TextStyle, col, el, row, text};

use crate::app::State;
use crate::i18n;
use crate::model::{self, Wallet};
use crate::t;
use crate::ui::{self, icons};
use crate::{theme::AppTheme, tn};

pub fn list(s: &State, t: &AppTheme) -> El {
    // Before the first answer the screen is only the loading mark. It stands alone on purpose:
    // no New button and no placeholder rows to be mistaken for wallets while a slow network (or
    // the tunnel it needs) holds the read.
    if s.loading && s.wallets.is_empty() {
        return ui::screen(s, "list", t, el(), loading(t), None);
    }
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
    let actions = actions.child(ui::primary_icon(
        t,
        t!("list.new"),
        "list/new",
        rune::icon(&icons::PLUS, 19.0).color(t.on_brand),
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

/// The first cloud read in flight, alone and centred: the app's own badge (the hexagon and its
/// keyhole, as in the desktop icon) inside a slow orbit, with the comet's head sweeping the ring
/// and a dimmer arc travelling the inner circle. A slow network — the D1 round trip needs
/// whatever tunnel the device uses to reach Cloudflare — reads as the app thinking, not as an
/// empty list. Every track is a renderer-owned loop on the shared clock: it asks for frames only
/// while it is on screen and stops when the read answers and this subtree leaves the tree.
fn loading(t: &AppTheme) -> El {
    /// Room for the ring, the badge and its glow.
    const STAGE: f32 = 176.0;
    const BADGE: f32 = 96.0;
    const MARK: f32 = 56.0;

    // One orbit layer: same square, same origin, so the arcs stay concentric as they turn.
    let orbit = |glyph: &'static rune::Icon, ink: rune::Color, period: f64| {
        rune::icon(glyph, STAGE)
            .absolute(0.0, 0.0)
            .color(ink)
            .a11y_hidden()
            .role("presentation")
            .looping(rune::LoopSpec::rotation(period))
    };
    let badge = el()
        .absolute((STAGE - BADGE) / 2.0, (STAGE - BADGE) / 2.0)
        .size(BADGE, BADGE)
        .radius(BADGE / 2.0)
        .fill(t.brand)
        .shadow(10.0, 26.0, t.brand.alpha(0.22))
        // A breath, slower than the orbit, so the mark never looks frozen between turns.
        .looping(rune::LoopSpec::scale(2.6, 0.0, 0.97, 1.03))
        .a11y_hidden()
        .child(
            rune::icon(&icons::APP_MARK, MARK)
                .absolute((BADGE - MARK) / 2.0, (BADGE - MARK) / 2.0)
                .color(t.on_brand),
        );
    let stage = el()
        .key("list/loading-mark")
        .size(STAGE, STAGE)
        .role("progressbar")
        .label(t!("list.loading"))
        .child(
            rune::icon(&icons::ORBIT_RING, STAGE)
                .absolute(0.0, 0.0)
                .color(t.line_strong)
                .a11y_hidden(),
        )
        .child(orbit(&icons::ORBIT_TAIL, t.brand.alpha(0.30), 3.2))
        .child(orbit(&icons::ORBIT_HEAD, t.brand, 1.8))
        .child(badge);

    col()
        .key("list/loading")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(20.0)
        .child(stage)
        .child(
            // The mark above already carries this string as the progressbar's name; the
            // caption is the same sentence for the eye, so it is not announced twice.
            text(t!("list.loading"))
                .font(ui::CAPTION_LH)
                .color(t.muted)
                .w_full()
                .wrap()
                .align(Align::Center)
                .a11y_hidden(),
        )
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
                    wallet.balance(model::Asset::Usdt),
                    model::Asset::Usdt.decimals(),
                    model::Asset::Usdt.display_frac(),
                ) + " USDT",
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
