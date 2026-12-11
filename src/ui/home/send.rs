use rune::{Align, El, TextStyle, col, el, text};
use crate::app::{SendStage, State};
use crate::i18n;
use crate::model;
use crate::t;
use crate::theme::{metrics, AppTheme};
use crate::ui::{self, icons};

mod parts;

use parts::*;

pub fn send(s: &State, t: &AppTheme) -> El {
    let k = crate::theme::kit(t.dark);
    // 转账不是分页，没有顶部子菜单；标题栏的返回按钮回到钱包主页。填写阶段在标题栏
    // 右侧放转账设置，进入签名/结果后不再露出一个不会影响当前交易的按钮。
    let trailing = (s.send.stage == SendStage::Compose).then(|| edit_assets(t));
    let top = ui::header(t, t!("send.title"), true, trailing);
    let mut items: Vec<El> = Vec::new();
    let mut footer: Option<El> = None;

    match s.send.stage {
        SendStage::Compose => {
            items.push(asset_picker(s, t));
            items.push(
                text(i18n::tf(
                    "send.available",
                    &[
                        (
                            "amount",
                            &model::format_amount(
                                s.balance(s.send.asset),
                                s.send.asset.decimals(),
                                4,
                            ),
                        ),
                        ("symbol", s.send.asset.symbol()),
                    ],
                ))
                .font(ui::CAPTION)
                .color(t.muted)
                .w_full(),
            );
            items.push(
                col()
                    .w_full()
                    .gap(metrics::PAD)
                    .child(ui::labelled(
                        &k,
                        t!("send.to"),
                        ui::input_trailing(
                            &k,
                            "send/to",
                            &s.send.to,
                            |s: &mut State| &mut s.send.to,
                            t!("send.to_placeholder"),
                            ui::InputTrailing {
                                mode: rune::InputMode::Text,
                                trailing: Some(scan_icon(t)),
                            },
                            |s: &mut State, _: &mut rune::Tx| s.review_send(),
                        ),
                    ))
                    .child(ui::labelled(
                        &k,
                        t!("send.amount"),
                        ui::input_trailing(
                            &k,
                            "send/amount",
                            &s.send.amount,
                            |s: &mut State| &mut s.send.amount,
                            model::amount_hint(),
                            ui::InputTrailing {
                                mode: rune::InputMode::Decimal,
                                // Transfer settings can hide the shortcut; the field itself stays.
                                trailing: s.send_settings
                                    .show_max
                                    .then(|| max_button(t)),
                            },
                            |s: &mut State, _: &mut rune::Tx| s.review_send(),
                        ),
                    )),
            );
            if let Some(problem) = s.send_hint() {
                items.push(
                    text(i18n::t(problem))
                        .font(ui::CAPTION_LH)
                        .color(t.danger)
                        .w_full()
                        .wrap(),
                );
            }
            // Review stays tappable while the form is incomplete: pressing it is what runs
            // the check and shows the error under the fields.
            footer = Some(ui::footer([ui::primary(
                t,
                t!("send.review"),
                "send/review",
                true,
                |s: &mut State| s.review_send(),
            )]));
        }
        SendStage::Review | SendStage::Signing => {
            let to = s.send.to.text.trim().to_string();
            items.push(
                col()
                    .w_full()
                    .gap(metrics::PAD)
                    .items_center()
                    .pt(metrics::PAD)
                    .child(
                        text(model::format_amount(
                            s.send_amount_raw(),
                            s.send.asset.decimals(),
                            6,
                        ))
                        .font(TextStyle::new(30.0, 600.0))
                        .color(t.text),
                    )
                    .child(
                        text(s.send.asset.symbol())
                            .font(TextStyle::new(13.0, 600.0))
                            .color(t.muted),
                    ),
            );
            items.push(
                ui::card(t)
                    .gap(metrics::PAD)
                    // The recipient is the one address the user has to check, and the review is
                    // the last chance to do it: the whole address is shown and wraps, never a
                    // shortened one.
                    .child(text(t!("send.to")).font(ui::BODY).color(t.muted))
                    .child(ui::address_chip(t, &to, false, "send/to")),
            );
            items.push(
                ui::card(t)
                    .gap(metrics::PAD)
                    // The sender is this wallet, whose address the user already knows; its name
                    // identifies it better than 42 hex characters repeated back.
                    .child(text_row(
                        t,
                        t!("send.from"),
                        s.wallet().map(|w| w.name.clone()).unwrap_or_default(),
                    ))
                    .child(ui::divider(t))
                    .child(info_row(
                        t,
                        t!("send.fee"),
                        format!("≈ {} POL", model::format_amount(s.fee(), 18, 6)),
                    ))
                    .child(ui::divider(t))
                    .child(info_row(
                        t,
                        t!("send.send_amount"),
                        format!(
                            "{} {}",
                            model::format_amount(
                                s.send_amount_raw(),
                                s.send.asset.decimals(),
                                6
                            ),
                            s.send.asset.symbol()
                        ),
                    )),
            );

            if s.send.stage == SendStage::Signing {
                items.push(signing_track(t, s.send.phase));
            } else {
                footer = Some(ui::footer([ui::primary_tx(
                    t,
                    t!("send.sign"),
                    "send/sign",
                    true,
                    |s: &mut State, tx: &mut rune::Tx| s.confirm_send(tx.clock()),
                )]));
            }
        }
        SendStage::Sent => {
            items.push(
                col()
                    .w_full()
                    .gap(metrics::PAD)
                    .items_center()
                    .pt(metrics::PAD)
                    .child(
                        el().size(72.0, 72.0)
                            .radius(36.0)
                            .center()
                            .fill(t.ok.alpha(0.15))
                            .child(icons::check(32.0, t.ok)),
                    )
                    .child(text(t!("send.sent_title")).font(ui::TITLE).color(t.text))
                    .child(
                        text(i18n::tf(
                            "send.sent_body",
                            &[
                                (
                                    "amount",
                                    &model::format_amount(
                                        s.send_amount_raw(),
                                        s.send.asset.decimals(),
                                        6,
                                    ),
                                ),
                                ("symbol", s.send.asset.symbol()),
                                ("to", &model::short_address(&s.send.to.text)),
                            ],
                        ))
                        .font(ui::BODY_LH)
                        .color(t.muted)
                        .align(Align::Center),
                    )
                    .child(match s.send.confirmed {
                        Some(true) => text(t!("send.confirmed")).font(ui::CAPTION).color(t.ok),
                        Some(false) => text(t!("send.reverted")).font(ui::CAPTION).color(t.danger),
                        None => text(t!("send.pending")).font(ui::CAPTION).color(t.faint),
                    }),
            );
            let hash = s.send.hash.clone();
            let url = s.network.explorer_tx(&hash);
            items.push(
                ui::card(t)
                    .gap(metrics::PAD)
                    .child(
                        text(t!("send.hash"))
                            .font(ui::MICRO)
                            .color(t.faint)
                            .text_case(rune::TextCase::Uppercase),
                    )
                    .child(
                        text(hash.clone())
                            .font(ui::MONO)
                            .color(t.text)
                            .wrap_anywhere(),
                    )
                    .child(ui::divider(t))
                    .child(ui::nav_row_tx(
                        t,
                        "send/explorer",
                        t!("send.view"),
                        None,
                        move |_s: &mut State, tx: &mut rune::Tx| {
                            let _ = tx.open_url(&url);
                        },
                    )),
            );
            let mut actions = Vec::new();
            // The worker polls the receipt for a bounded time. If it gave up, the hash is still
            // real and on chain: offer a read-only recheck instead of leaving "waiting" forever.
            if s.send.confirmed.is_none() && !s.send_checking() {
                actions.push(ui::secondary(
                    t,
                    t!("send.check_status"),
                    "send/check",
                    |s: &mut State| s.check_receipt(),
                ));
            }
            actions.push(ui::primary(
                t,
                t!("send.back_home"),
                "send/home",
                true,
                |s: &mut State| s.finish_send(),
            ));
            footer = Some(ui::footer(actions));
        }
        SendStage::Failed(failure) => {
            items.push(
                col()
                    .w_full()
                    .gap(metrics::PAD)
                    .items_center()
                    .pt(metrics::PAD)
                    .child(
                        el().size(72.0, 72.0)
                            .radius(36.0)
                            .center()
                            .fill(t.danger_soft)
                            .child(icons::alert(32.0, t.danger)),
                    )
                    .child(
                        text(i18n::t(failure.title_key()))
                            .font(ui::TITLE)
                            .color(t.text)
                            .align(Align::Center),
                    )
                    .child(
                        text(i18n::t(failure.body_key()))
                            .font(ui::BODY_LH)
                            .color(t.muted)
                            .w_full()
                            .wrap()
                            .align(Align::Center),
                    ),
            );
            footer = Some(ui::footer([
                ui::primary(
                    t,
                    t!("common.retry"),
                    "send/retry",
                    true,
                    |s: &mut State| s.retry_send(),
                ),
                ui::secondary(t, t!("common.cancel"), "send/cancel", |s: &mut State| {
                    s.finish_send()
                }),
            ]));
        }
    }

    if let Some(footer) = footer {
        items.push(footer.pt(metrics::PAD));
    }
    ui::swipe_back(ui::screen(s, "send", t, top, ui::body(items), None))
}

