use rune::{El, col, row, text};
use crate::app::State;
use crate::t;
use crate::theme::{metrics, AppTheme};
use crate::ui::{self};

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
        ui::input_submit(
            &k,
            "home/rename-input",
            &s.wallet_detail.rename,
            |s: &mut State| &mut s.wallet_detail.rename,
            t!("create.name_placeholder"),
            false,
            |s: &mut State, tx: &mut rune::Tx| s.commit_rename(tx.clock()),
        ),
        row()
            .w_full()
            .gap(metrics::PAD)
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

mod activity;
mod balance;
mod dashboard;
mod detail;
mod receive;
mod send;

pub use activity::history;
pub use dashboard::home;
pub use detail::tx_detail;
pub use receive::receive;
pub use send::send;
