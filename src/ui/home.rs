//! The wallet home and the send flow: balances, receive, and the one signing path.

use rune::{Align, El, GrowthSpec, TextCase, TextStyle, col, el, row, text};

use crate::app::{SendStage, State};
use crate::i18n;
use crate::model::{self, Asset, Network, SignPhase};
use crate::t;
use crate::theme::{AppTheme, metrics};
use crate::ui::{self, icons};

/// How many recent transfers the home card previews before "See all" opens the full history.
const HOME_PREVIEW: usize = 5;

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
            .gap(8.0)
            .pt(2.0)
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
            .gap(8.0)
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
            .gap(8.0)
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
                            .gap(10.0)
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
                                    .gap(2.0)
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
            .gap(8.0)
            .child(ui::section(t, t!("home.section_danger")))
            .child(
                ui::card(t)
                    .gap(10.0)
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
                            .gap(8.0)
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

/// The rename dialog, drawn in the same panel as the transfer detail. The title already says
/// what the one field is for, so there is no second "Name" label and no divider to separate
/// them. It is an overlay so the page underneath keeps its scroll, and Escape or an outside
/// press cancels exactly like the Cancel button.
pub fn rename_dialog(s: &State, t: &AppTheme) -> El {
    let k = crate::theme::kit(t.dark);
    let children = vec![
        text(t!("home.edit_name"))
            .font(ui::HEADING)
            .color(t.text)
            .w_full()
            .wrap(),
        ui::input(
            &k,
            "home/rename-input",
            &s.wallet_detail.rename,
            |s: &mut State| &mut s.wallet_detail.rename,
            t!("create.name_placeholder"),
            false,
        ),
        row()
            .w_full()
            .gap(8.0)
            .child(col().grow(1.0).min_w(0.0).child(ui::primary_tx(
                t,
                t!("common.save"),
                "home/rename-save",
                true,
                |s: &mut State, tx: &mut rune::Tx| s.commit_rename(tx.clock()),
            )))
            .child(col().grow(1.0).min_w(0.0).child(
                // Matches the primary's height: side by side, a 46 pt secondary next to a
                // 52 pt primary reads as a misaligned row, not as a hierarchy.
                ui::secondary(t, t!("common.cancel"), "home/rename-cancel", |s: &mut State| {
                    s.cancel_rename()
                })
                .h(52.0),
            )),
    ];
    ui::dialog(t, "rename-dialog", t!("home.edit_name"), children, |s: &mut State| {
        s.cancel_rename()
    })
}

/// 收款页：地址二维码 + 完整地址 + 复制，不再是浮在市场上的弹框。
pub fn receive(s: &State, t: &AppTheme) -> El {
    let top = ui::header(t, t!("home.receive"), true, None);
    let mut items: Vec<El> = Vec::new();

    let Some(wallet) = s.wallet() else {
        items.push(ui::empty(
            t,
            icons::globe(26.0, t.faint),
            t!("list.empty_title"),
            t!("list.empty_body"),
        ));
        return ui::screen(s, "receive", t, top, ui::body(items), None);
    };

    let address = wallet.address.clone();
    items.push(
        ui::card(t)
            .key("receive/qr-card")
            .gap(10.0)
            .items_center()
            .child(ui::qr("receive/qr", &address, 238.0))
            .child(
                text(t!("receive.hint"))
                    .font(ui::CAPTION_LH)
                    .color(t.muted)
                    .w_full()
                    .wrap()
                    .align(Align::Center),
            ),
    );

    let full = address.clone();
    items.push(
        col()
            .key("receive/address")
            .w_full()
            .gap(10.0)
            .padding(14.0)
            .radius(metrics::CARD_RADIUS)
            .fill(t.surface)
            .border(1.0, t.line)
            .child(
                text(t!("home.address"))
                    .font(ui::MICRO)
                    .color(t.faint)
                    .text_case(rune::TextCase::Uppercase),
            )
            .child(
                text(address.clone())
                    .key("receive/address/text")
                    .font(TextStyle::new(13.0, 500.0).mono())
                    .color(t.text)
                    .w_full()
                    .wrap_anywhere(),
            )
            .child(ui::divider(t))
            .child(
                row()
                    .key("receive/copy")
                    .role("button")
                    .label(t!("common.copy"))
                    .help(t!("common.copy"))
                    .focusable(true)
                    .w_full()
                    .h(38.0)
                    .radius(11.0)
                    .center()
                    .fill(t.brand_soft)
                    .hover(t.brand.alpha(0.24))
                    .motion(rune::tok::motion::SNAPPY)
                    .on_press_tx(move |s: &mut State, tx: &mut rune::Tx| {
                        tx.copy(full.clone());
                        s.show_toast("toast.copied", tx.clock());
                    })
                    .child(text(t!("common.copy")).font(ui::LABEL).color(t.brand)),
            ),
    );

    ui::swipe_back(ui::screen(s, "receive", t, top, ui::body(items), None))
}

fn balance_card(t: &AppTheme, pol: u128, usdt: u128, usdc: u128) -> El {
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
        .padding(18.0)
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
fn asset_row(asset: Asset, raw: u128, ink: rune::Color, ink_soft: rune::Color) -> El {
    row()
        .w_full()
        .gap(12.0)
        .center_y()
        .py(9.0)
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
                .gap(5.0)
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
fn backup_prompt_card(t: &AppTheme) -> El {
    col()
        .key("home/backup-prompt")
        .w_full()
        .gap(10.0)
        .padding(14.0)
        .radius(metrics::CARD_RADIUS)
        .fill(t.warn_soft)
        .child(
            row()
                .w_full()
                .gap(9.0)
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
        .child(ui::primary(
            t,
            t!("home.backup_prompt_action"),
            "home/backup-prompt-open",
            true,
            |s: &mut State| s.open_backup(),
        ))
        .child(ui::secondary(
            t,
            t!("common.later"),
            "home/backup-prompt-later",
            |s: &mut State| s.dismiss_backup_prompt(),
        ))
}

fn action_row(_s: &State, t: &AppTheme) -> El {
    row()
        .w_full()
        .gap(10.0)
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
                .gap(8.0)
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
                .gap(8.0)
                .fill(t.brand)
                .hover(ui::lighten(t.brand, t.dark))
                .press_scale(0.985)
                .motion(rune::tok::motion::SNAPPY)
                .on_press(|s: &mut State| s.open_send())
                .child(icons::send(17.0, t.on_brand))
                .child(text(t!("home.send")).font(ui::LABEL).color(t.on_brand)),
        )
}

/// The Activity heading, with "See all" once there is something to expand.
fn activity_header(t: &AppTheme, show_all: bool) -> El {
    let action = show_all.then(|| {
        row()
            .key("home/activity-all")
            .role("button")
            .label(t!("home.activity_all"))
            .focusable(true)
            .h(26.0)
            .px(6.0)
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

/// A transfer's absolute timestamp in the user's current time zone: the stored UTC instant moved
/// by the OS offset (daylight saving included), not a relative label. The zone is read from the
/// OS; the instant itself is fixed, so this is not a clock read.
fn local_datetime(epoch_ms: i64) -> String {
    format_time(rune::LocalTime::at(epoch_ms))
}

fn format_time(time: rune::LocalTime) -> String {
    let sign = if time.offset >= 0 { '+' } else { '-' };
    let offset = time.offset.abs();
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC{}{:02}:{:02}",
        time.year,
        time.month,
        time.day,
        time.hour,
        time.minute,
        time.second,
        sign,
        offset / 3600,
        offset % 3600 / 60
    )
}

/// A transfer's signed amount, shared by the list row and the detail dialog.
fn signed_amount(transfer: &model::Transfer) -> String {
    format!(
        "{}{} {}",
        if transfer.incoming { "+" } else { "−" },
        model::format_amount(transfer.amount, transfer.asset.decimals(), 4),
        transfer.asset.symbol()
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
        .gap(12.0)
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
            .gap(2.0)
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

/// One labelled value in the transfer dialog. The chip supplies its own copy control.
fn detail_field(t: &AppTheme, label: impl Into<String>, value: El) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(
            text(label.into())
                .font(ui::MICRO)
                .color(t.faint)
                .text_case(TextCase::Uppercase),
        )
        .child(value)
}

/// The transfer detail dialog: the direction and amount, the full counterparty and hash, the
/// time, and the explorer link. It is an overlay, so the home preview and the history list open
/// the same one and keep their scroll position.
pub fn tx_detail(
    t: &AppTheme,
    transfer: &model::Transfer,
    created_at: i64,
    network: Network,
) -> El {
    let incoming = transfer.incoming;
    let direction = if incoming {
        i18n::t("tx.received")
    } else {
        i18n::t("tx.sent")
    };
    let counterparty = if incoming {
        i18n::t("tx.from")
    } else {
        i18n::t("tx.to")
    };
    let (status, status_color) = match transfer.confirmed {
        Some(true) => (i18n::t("send.confirmed"), t.ok),
        Some(false) => (i18n::t("send.reverted"), t.danger),
        None => (i18n::t("send.pending"), t.faint),
    };
    let at = local_datetime(transfer.at.max(created_at));
    let url = network.explorer_tx(&transfer.hash);
    let children = vec![
        text(t!("tx.title"))
            .font(ui::HEADING)
            .color(t.text)
            .w_full()
            .wrap(),
        col()
            .w_full()
            .gap(2.0)
            .child(text(direction).font(ui::CAPTION).color(t.muted))
            .child(
                text(signed_amount(transfer))
                    .font(ui::TITLE)
                    .color(if incoming { t.ok } else { t.text }),
            )
            .child(text(status).font(ui::CAPTION).color(status_color)),
        ui::divider(t),
        detail_field(
            t,
            counterparty,
            ui::address_chip(t, &transfer.counterparty, false, "tx/address"),
        ),
        detail_field(
            t,
            t!("send.hash"),
            ui::hash_chip(t, &transfer.hash, "tx/hash"),
        ),
        detail_field(
            t,
            t!("tx.time"),
            text(at)
                .font(ui::BODY)
                .color(t.text)
                .w_full()
                .wrap_anywhere(),
        ),
        ui::nav_row_tx(
            t,
            "tx/explorer",
            t!("send.view"),
            None,
            move |_s: &mut State, tx: &mut rune::Tx| {
                let _ = tx.open_url(&url);
            },
        ),
        ui::secondary(t, t!("common.close"), "tx/close", |s: &mut State| {
            s.close_tx_detail()
        }),
    ];
    ui::dialog(t, "tx-detail", t!("tx.title"), children, |s: &mut State| {
        s.close_tx_detail()
    })
}

fn activity_card(t: &AppTheme, transfers: &[model::Transfer], created_at: i64, now: i64) -> El {
    if transfers.is_empty() {
        return ui::card(t).child(
            text(t!("home.empty_activity"))
                .font(ui::CAPTION)
                .color(t.faint)
                .w_full()
                .py(6.0),
        );
    }
    let mut card = ui::card(t).gap(0.0).py(4.0);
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
        .py(4.0)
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

// --------------------------------------------------------------------- send

pub fn send(s: &State, t: &AppTheme) -> El {
    let k = crate::theme::kit(t.dark);
    // 转账不是分页，没有顶部子菜单；标题栏的返回按钮回到钱包主页。
    let top = ui::header(t, t!("send.title"), true, None);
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
                    .gap(10.0)
                    .child(ui::labelled(
                        &k,
                        t!("send.to"),
                        ui::input_trailing(
                            &k,
                            "send/to",
                            &s.send.to,
                            |s: &mut State| &mut s.send.to,
                            t!("send.to_placeholder"),
                            false,
                            Some(scan_icon(t)),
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
                            false,
                            Some(max_button(t)),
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
            footer = Some(ui::footer([ui::primary(
                t,
                t!("send.review"),
                "send/review",
                s.send_problem().is_none(),
                |s: &mut State| s.review_send(),
            )]));
        }
        SendStage::Review | SendStage::Signing => {
            let to = s.send.to.text.trim().to_string();
            items.push(
                col()
                    .w_full()
                    .gap(4.0)
                    .items_center()
                    .pt(10.0)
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
                    .gap(8.0)
                    // The recipient is the one address the user has to check, and the review is
                    // the last chance to do it: the whole address is shown and wraps, never a
                    // shortened one.
                    .child(text(t!("send.to")).font(ui::BODY).color(t.muted))
                    .child(ui::address_chip(t, &to, false, "send/to")),
            );
            items.push(
                ui::card(t)
                    .gap(10.0)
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
                    .gap(12.0)
                    .items_center()
                    .pt(30.0)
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
                    .gap(8.0)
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
                |s: &mut State| {
                    s.clear_send_form();
                    s.screen = crate::app::Screen::Home;
                    s.start_refresh();
                },
            ));
            footer = Some(ui::footer(actions));
        }
        SendStage::Failed(failure) => {
            items.push(
                col()
                    .w_full()
                    .gap(12.0)
                    .items_center()
                    .pt(30.0)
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
                    |s: &mut State| {
                        s.send.stage = SendStage::Review;
                    },
                ),
                ui::secondary(t, t!("common.cancel"), "send/cancel", |s: &mut State| {
                    s.clear_send_form();
                    s.screen = crate::app::Screen::Home;
                    s.start_refresh();
                }),
            ]));
        }
    }

    if let Some(footer) = footer {
        items.push(footer.pt(6.0));
    }
    ui::swipe_back(ui::screen(s, "send", t, top, ui::body(items), None))
}

/// Fills the amount field with the whole balance, less the fee on the native asset. It sits in
/// the field's trailing slot so "max" reads as part of the amount, not a separate step below it.
fn max_button(t: &AppTheme) -> El {
    row()
        .key("send/max")
        .role("button")
        .label(t!("send.max"))
        .focusable(true)
        .h(30.0)
        .px(10.0)
        .radius(9.0)
        .center()
        .fill(t.brand_soft)
        .hover(t.brand.alpha(0.24))
        .motion(rune::tok::motion::SNAPPY)
        .on_press(|s: &mut State| {
            let mut raw = s.balance(s.send.asset);
            if s.send.asset.is_native() {
                // Leave enough POL for the network fee.
                raw = raw.saturating_sub(s.fee());
            }
            s.send.amount = rune::TextEdit::new(model::format_amount(
                raw,
                s.send.asset.decimals(),
                s.send.asset.decimals() as usize,
            ));
        })
        .child(text(t!("send.max")).font(ui::MICRO).color(t.brand))
}

/// The scanner control inside the recipient field: an icon only, named for readers and tests.
/// It lives in `TextInput`'s trailing slot, so it shares the field's border and hit row.
fn scan_icon(t: &AppTheme) -> El {
    row()
        .key("send/scan")
        .role("button")
        .label(t!("send.scan"))
        .focusable(true)
        .size(30.0, 30.0)
        .radius(9.0)
        .center()
        .fill(rune::Color::TRANSPARENT)
        .hover(t.brand_soft)
        .press(t.brand.alpha(0.24))
        .motion(rune::tok::motion::SNAPPY)
        .on_press(|s: &mut State| s.open_scan())
        .child(icons::qr(18.0, t.brand))
}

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
        .child(text(value).font(ui::MONO).color(t.text).truncate())
}

/// The same row as `info_row` for a value that is prose (a wallet name), not a figure. An
/// address, hash or amount is monospace; a name keeps the body face so it reads like a name.
fn text_row(t: &AppTheme, label: &'static str, value: String) -> El {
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
        .child(text(value).font(ui::BODY).color(t.text).truncate())
}

fn asset_picker(s: &State, t: &AppTheme) -> El {
    let mut track = row()
        .key("send/assets")
        .role("tablist")
        .label(t!("send.asset"))
        .w_full()
        .gap(4.0)
        .padding(4.0)
        .radius(14.0)
        .fill(t.surface);
    for asset in Asset::ALL {
        let selected = s.send.asset == asset;
        track = track.child(
            row()
                .key(format!("send/asset/{}", asset.symbol()))
                .role("tab")
                .label(asset.symbol())
                .checked(selected)
                .focusable(true)
                .grow(1.0)
                .h(38.0)
                .radius(10.0)
                .center()
                .fill(if selected {
                    t.surface_2
                } else {
                    rune::Color::TRANSPARENT
                })
                .hover(t.surface_2)
                .motion(rune::tok::motion::SNAPPY)
                .on_press(move |s: &mut State| {
                    s.send.asset = asset;
                    s.send.amount = rune::TextEdit::new("");
                })
                .child(
                    text(asset.symbol())
                        .font(TextStyle::new(13.0, if selected { 600.0 } else { 500.0 }))
                        .color(if selected { t.text } else { t.muted }),
                ),
        );
    }
    track
}

fn signing_track(t: &AppTheme, phase: SignPhase) -> El {
    // The phase in `phase` is the one in flight: everything before it is done, everything after
    // it has not started. Nothing here can claim work that has not happened.
    let steps = [
        i18n::t(SignPhase::Authorizing.label_key()),
        i18n::t(SignPhase::Signing.label_key()),
        i18n::t(SignPhase::Broadcast.label_key()),
    ];
    let mut list = col().key("send/signing").w_full().gap(0.0).pt(6.0);
    for (i, label) in steps.iter().enumerate() {
        let done = i < phase.index();
        let active = i == phase.index();
        list = list.child(
            row()
                .key(format!("send/phase/{i}"))
                .w_full()
                .h(44.0)
                .gap(10.0)
                .center_y()
                .child(if done {
                    el().size(22.0, 22.0)
                        .radius(11.0)
                        .center()
                        .fill(t.ok.alpha(0.15))
                        .child(icons::check(13.0, t.ok))
                } else if active {
                    el().size(22.0, 22.0)
                        .radius(11.0)
                        .center()
                        .fill(t.brand_soft)
                        .child(el().size(8.0, 8.0).radius(4.0).fill(t.brand))
                } else {
                    el().size(22.0, 22.0)
                        .radius(11.0)
                        .border(1.5, t.line_strong)
                })
                .child(
                    text(*label)
                        .font(ui::BODY)
                        .color(if done || active { t.text } else { t.faint })
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                ),
        );
    }
    list
}

#[cfg(test)]
mod tests {
    use super::format_time;

    /// The detail dialog shows the stored instant as a wall clock in the zone that applies, with
    /// its offset, instead of a relative label. `at_offset` keeps the test independent of the
    /// machine's own time zone.
    #[test]
    fn a_transfer_time_is_absolute_in_its_zone() {
        assert_eq!(
            format_time(rune::LocalTime::at_offset(0, 8 * 3600)),
            "1970-01-01 08:00:00 UTC+08:00"
        );
        assert_eq!(
            format_time(rune::LocalTime::at_offset(0, -(5 * 3600))),
            "1969-12-31 19:00:00 UTC-05:00"
        );
        assert_eq!(
            format_time(rune::LocalTime::at_offset(0, 5 * 3600 + 30 * 60)),
            "1970-01-01 05:30:00 UTC+05:30"
        );
    }
}
