//! The key backup screen: read the warning, choose QR or encrypted file.
//!
//! This is the one screen allowed to hold a private key outside the vault, and it holds it for
//! one stage only: `backup/back`, `common.done` and every route out of the screen clear it.
//! The QR path paints the key straight from a `Zeroizing<String>`; the file path encrypts on a
//! worker thread and never puts the key in the view at all.
//!
//! Both methods are behind the same system gate as a transfer: tapping either card asks the
//! operating system who is present, and the page opens only after it answers. The QR page then
//! reads the key in that same step (there is no second confirm button); while the check runs, or
//! after it was refused, the options page says so instead of moving on.

use rune::{Align, El, col, el, row, text};

use crate::app::{BackupStage, State};
use crate::backup;
use crate::i18n;
use crate::t;
use crate::theme::{AppTheme, metrics};
use crate::ui::{self, icons};

pub fn backup(s: &State, t: &AppTheme) -> El {
    let top = ui::header(t, t!("backup.title"), true, None);
    let mut items: Vec<El> = Vec::new();

    match s.backup.stage {
        BackupStage::Warning => warning(t, &mut items),
        BackupStage::Options => options(s, t, &mut items),
        BackupStage::Qr => qr_stage(s, t, &mut items),
        BackupStage::File => file_stage(s, t, &mut items),
    }

    ui::screen(s, "backup", t, top, ui::body(items), None)
}

fn warning(t: &AppTheme, items: &mut Vec<El>) {
    items.push(
        ui::card(t)
            .gap(metrics::PAD)
            .items_center()
            .child(
                el().size(58.0, 58.0)
                    .radius(29.0)
                    .center()
                    .fill(t.danger_soft)
                    .child(icons::key(27.0, t.danger)),
            )
            .child(
                text(t!("backup.warning_title"))
                    .font(ui::TITLE)
                    .color(t.text)
                    .w_full()
                    .wrap()
                    .align(Align::Center),
            )
            .child(
                text(t!("backup.warning_body"))
                    .font(ui::BODY_LH)
                    .color(t.muted)
                    .w_full()
                    .wrap()
                    .align(Align::Center),
            ),
    );

    items.push(
        ui::card(t)
            .gap(metrics::PAD)
            .child(point(t, t!("backup.warning_point_1")))
            .child(point(t, t!("backup.warning_point_2")))
            .child(point(t, t!("backup.warning_point_3"))),
    );

    items.push(ui::footer([ui::primary(
        t,
        t!("backup.warning_ack"),
        "backup/acknowledge",
        true,
        |s: &mut State| s.backup_proceed(),
    )]));
}

fn point(t: &AppTheme, message: impl Into<String>) -> El {
    row()
        .w_full()
        .gap(metrics::PAD)
        .items_start()
        .child(
            el().size(6.0, 6.0)
                .radius(3.0)
                .pt(metrics::PAD)
                .fill(t.warn),
        )
        .child(
            text(message.into())
                .font(ui::CAPTION_LH)
                .color(t.muted)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
}

fn options(s: &State, t: &AppTheme, items: &mut Vec<El>) {
    items.push(ui::section(t, t!("backup.choose_title")));
    items.push(method(
        t,
        "backup/method-qr",
        icons::key(20.0, t.brand),
        t!("backup.qr_title"),
        t!("backup.qr_body"),
        |s: &mut State| s.backup_open_qr(),
    ));
    items.push(method(
        t,
        "backup/method-file",
        icons::file(20.0, t.brand),
        t!("backup.file_title"),
        t!("backup.file_body"),
        |s: &mut State| s.backup_open_file(),
    ));
    // The page does not move until the system answers: the notice is the only feedback while
    // the platform's prompt is up, and it is where a refusal lands.
    if s.backup.pending.is_some() {
        items.push(ui::notice(
            t,
            icons::shield(15.0, t.muted),
            t!("backup.gate_waiting"),
        ));
    }
    if let Some(error) = s.backup.error {
        items.push(ui::notice(t, icons::alert(15.0, t.warn), i18n::t(error)));
    }
}

fn method<F>(
    t: &AppTheme,
    key: &str,
    icon: El,
    title: &str,
    body: &str,
    on: F,
) -> El
where
    F: Fn(&mut State) + 'static,
{
    ui::card(t)
        .key(key)
        .role("button")
        .label(title)
        .focusable(true)
        .hover(t.surface_2)
        .press(t.line)
        .motion(rune::tok::motion::SNAPPY)
        .on_press(on)
        .child(
            row()
                .w_full()
                .gap(metrics::PAD)
                .center_y()
                .child(
                    el().size(42.0, 42.0)
                        .radius(13.0)
                        .center()
                        .fill(t.brand_soft)
                        .child(icon),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(metrics::PAD)
                        .child(
                            text(title.to_string())
                                .font(ui::HEADING)
                                .color(t.text)
                                .w_full()
                                .truncate(),
                        )
                        .child(
                            text(body.to_string())
                                .font(ui::CAPTION_LH)
                                .color(t.muted)
                                .w_full()
                                .wrap(),
                        ),
                )
                .child(icons::chevron_right(15.0, t.faint)),
        )
}

fn qr_stage(s: &State, t: &AppTheme, items: &mut Vec<El>) {
    if s.backup.working {
        items.push(ui::notice(
            t,
            icons::shield(15.0, t.muted),
            t!("backup.qr_working"),
        ));
        return;
    }
    if let Some(secret) = s.backup.secret.as_deref() {
        items.push(ui::notice(
            t,
            icons::alert(15.0, t.warn),
            t!("backup.qr_notice"),
        ));
        items.push(
            ui::card(t)
                .key("backup/qr-card")
                .gap(metrics::PAD)
                .items_center()
                .child(
                    text(t!("backup.qr_label"))
                        .key("backup/qr-title")
                        .font(ui::HEADING)
                        .color(t.text)
                        .w_full()
                        .align(Align::Center),
                )
                .child(
                    ui::qr("backup/qr", secret, 238.0)
                        .label(t!("backup.qr_label")),
                ),
        );
        if let Some(wallet) = s.wallet() {
            // The code holds the key; this block holds the address, so it names the wallet and
            // labels the value. Without the label a bare `0x…` under a page titled "Back up
            // key" reads as the key itself (a key is `0x` + 64 hex, an address `0x` + 40).
            items.push(
                col()
                    .key("backup/owner")
                    .w_full()
                    .gap(metrics::PAD)
                    .padding(metrics::PAD)
                    .radius(metrics::CARD_RADIUS)
                    .fill(t.surface)
                    .border(1.0, t.line)
                    .child(
                        col()
                            .key("backup/address-block")
                            .w_full()
                            .gap(metrics::PAD)
                            // The name sits on the label's line, right-aligned and in the same
                            // quiet style: it names the wallet the address below belongs to
                            // without reading as a second value.
                            .child(
                                row()
                                    .key("backup/address-head")
                                    .w_full()
                                    .gap(metrics::PAD)
                                    .center_y()
                                    .child(
                                        text(t!("backup.address_label"))
                                            .key("backup/address-label")
                                            .font(ui::MICRO)
                                            .color(t.faint)
                                            .text_case(rune::TextCase::Uppercase)
                                            .grow(1.0)
                                            .min_w(0.0)
                                            .truncate(),
                                    )
                                    .child(
                                        // The name is the user's own text, so it keeps its
                                        // case; only the label is upper-cased.
                                        text(wallet.name.clone())
                                            .key("backup/owner-name")
                                            .font(ui::MICRO)
                                            .color(t.faint)
                                            .max_w(180.0)
                                            .truncate(),
                                    ),
                            )
                            .child(ui::address_chip(t, &wallet.address, false, "backup/address")),
                    ),
            );
        }
        items.push(ui::footer([ui::secondary(
            t,
            t!("common.done"),
            "backup/qr-done",
            |s: &mut State| s.backup_done(),
        )]));
        return;
    }

    // The system gate already passed, so the key read started with this page. Reaching this
    // branch means that read failed (the vault or the cloud did not answer): say why and offer
    // a retry, without a second confirmation step.
    if let Some(error) = s.backup.error {
        items.push(ui::notice(t, icons::alert(15.0, t.warn), i18n::t(error)));
    }
    items.push(ui::footer([
        ui::primary(t, t!("common.retry"), "backup/qr-retry", true, |s: &mut State| {
            s.backup_show_qr()
        }),
        ui::secondary(t, t!("common.cancel"), "backup/cancel", |s: &mut State| {
            s.backup_back()
        }),
    ]));
}

fn file_stage(s: &State, t: &AppTheme, items: &mut Vec<El>) {
    if let Some(path) = &s.backup.saved_path {
        items.push(
            ui::card(t)
                .key("backup/saved")
                .gap(metrics::PAD)
                .items_center()
                .child(
                    el().size(52.0, 52.0)
                        .radius(26.0)
                        .center()
                        .fill(t.brand_soft)
                        .child(icons::check(26.0, t.brand)),
                )
                .child(
                    text(t!("backup.saved_title"))
                        .font(ui::TITLE)
                        .color(t.text)
                        .w_full()
                        .wrap()
                        .align(Align::Center),
                )
                .child(
                    text(t!("backup.saved_body"))
                        .font(ui::BODY_LH)
                        .color(t.muted)
                        .w_full()
                        .wrap()
                        .align(Align::Center),
                ),
        );
        items.push(path_card(t, path));
        items.push(ui::footer([ui::primary(
            t,
            t!("backup.done"),
            "backup/file-done",
            true,
            |s: &mut State| s.backup_done(),
        )]));
        return;
    }

    items.push(ui::notice(
        t,
        icons::shield(15.0, t.muted),
        t!("backup.file_note"),
    ));
    if let Some(error) = s.backup.error {
        items.push(ui::notice(t, icons::alert(15.0, t.warn), i18n::t(error)));
    }

    let valid = !s.backup.working && !s.backup.picking;
    // Save and cancel are peers, so they share one row instead of stacking two full-width
    // buttons. Cancel takes the left half, as it does on every other pair in the app, and is
    // absent while a save or the picker is in flight: the one button left says what the form
    // is waiting for.
    let mut actions = Vec::new();
    if valid {
        actions.push(ui::secondary(
            t,
            t!("common.cancel"),
            "backup/cancel",
            |s: &mut State| s.backup_back(),
        ));
    }
    actions.push(ui::primary_tx(
        t,
        if s.backup.working {
            t!("backup.working")
        } else {
            t!("backup.save")
        },
        "backup/save",
        valid,
        |s: &mut State, tx: &mut rune::Tx| {
            if !backup::can_pick_path() {
                s.backup_save();
                return;
            }
            let Some(address) = s.backup_begin_save() else { return };
            let options = rune::FileDialogOptions {
                title: t!("backup.save_dialog_title").into(),
                directory: backup::suggested_dir(),
                file_name: Some(backup::file_name(&address)),
                ..Default::default()
            }
            .filter(t!("backup.filter_name"), &["json"])
            .add_to_recent(false);
            s.begin_backup_pick();
            tx.save_file(options, move |s: &mut State, result, _| match result {
                Ok(Some(path)) => s.backup_save_to(&address, path),
                Ok(None) => s.backup_save_cancelled(),
                Err(_) => s.backup_save_failed(),
            });
        },
    ));
    items.push(ui::actions(actions));
}

fn path_card(t: &AppTheme, path: &str) -> El {
    let copy = path.to_string();
    ui::card(t)
        .key("backup/path")
        .gap(metrics::PAD)
        .child(
            text(t!("backup.path"))
                .font(ui::MICRO)
                .color(t.faint)
                .text_case(rune::TextCase::Uppercase),
        )
        .child(
            text(path.to_string())
                .font(ui::MONO)
                .color(t.text)
                .w_full()
                .wrap_anywhere(),
        )
        .child(ui::divider(t))
        .child(
            row()
                .key("backup/copy-path")
                .role("button")
                .label(t!("backup.copy_path"))
                .help(t!("backup.copy_path"))
                .focusable(true)
                .w_full()
                .h(38.0)
                .radius(11.0)
                .center()
                .gap(metrics::PAD)
                .fill(t.brand_soft)
                .hover(t.brand.alpha(0.24))
                .motion(rune::tok::motion::SNAPPY)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    tx.copy(copy.clone());
                    s.show_toast("toast.path_copied", tx.clock());
                })
                .child(icons::copy(14.0, t.brand))
                .child(text(t!("backup.copy_path")).font(ui::LABEL).color(t.brand)),
        )
}

