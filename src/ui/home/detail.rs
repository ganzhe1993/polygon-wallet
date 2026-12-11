use rune::{El, TextCase, col, text};
use crate::app::{State};
use crate::i18n;
use crate::model::{self, Network};
use crate::t;
use crate::theme::{metrics, AppTheme};
use crate::ui::{self};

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
pub(super) fn signed_amount(transfer: &model::Transfer) -> String {
    format!(
        "{}{} {}",
        if transfer.incoming { "+" } else { "−" },
        model::format_amount(transfer.amount, transfer.asset.decimals(), 4),
        transfer.asset.symbol()
    )
}

/// One labelled value in the transfer dialog. The chip supplies its own copy control.
fn detail_field(t: &AppTheme, label: impl Into<String>, value: El) -> El {
    col()
        .w_full()
        .gap(metrics::PAD)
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
            .gap(metrics::PAD)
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
