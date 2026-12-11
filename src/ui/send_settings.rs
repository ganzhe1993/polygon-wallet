//! The transfer settings page: drag the coin display order, cap each coin, and show or hide the
//! Max shortcut.
//!
//! It is a screen rather than a dialog because the order is dragged and the caps are three
//! fields; the amount form stays underneath and is reached again by Back. Every control writes
//! through `State`; the page itself does no cloud or disk work. A changed cap is saved locally
//! on the keystroke and pushed to D1 after a short debounce, so a typed number is one request.

use rune::{El, col, el, row, text};
use rune_kit::{SortableItem, SortableKeyboardMode, SortableList, Switch, TextInput};

use crate::app::State;
use crate::i18n;
use crate::t;
use crate::theme::{metrics, AppTheme};
use crate::ui::{self, icons};

pub fn send_settings(s: &State, t: &AppTheme) -> El {
    let k = crate::theme::kit(t.dark);
    let top = ui::header(t, t!("send_settings.title"), true, None);
    let mut items: Vec<El> = Vec::new();

    // --- order: the whole row is the drag handle, so a finger does not have to find the grip.
    items.push(ui::section(t, t!("send_settings.order")));
    let order_items = s.send_asset_order().into_iter().map(|asset| {
        SortableItem::new(
            asset.symbol(),
            asset.symbol(),
            row()
                .key(format!("send-settings/order/{}", asset.symbol()))
                .w_full()
                .min_h(44.0)
                .gap(metrics::PAD)
                .center_y()
                .child(icons::grip(14.0, t.line_strong))
                .child(
                    el().size(28.0, 28.0)
                        .center()
                        .child(icons::asset_mark(asset, t.text)),
                )
                .child(
                    text(asset.symbol())
                        .font(ui::BODY)
                        .color(t.text)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                ),
        )
    });
    let sortable = SortableList::new("send-settings/order")
        .label(t!("send_settings.order"))
        .gap(metrics::PAD)
        // The page's own body scrolls; three rows never need a viewport of their own, and an
        // eager list without one lays them out in normal flow.
        .scrollable(false)
        .keyboard_mode(SortableKeyboardMode::AltArrowsOnly)
        .items(order_items)
        .state(&s.send_order.assets, |s: &mut State| &mut s.send_order.assets)
        .on_move(|s: &mut State, mv| s.move_send_asset(mv.from_index, mv.to_index))
        .build(&k);
    items.push(
        ui::card(t)
            .key("send-settings/order-card")
            .child(
                text(t!("send_settings.order_body"))
                    .font(ui::CAPTION_LH)
                    .color(t.muted)
                    .w_full()
                    .wrap(),
            )
            .child(sortable),
    );

    // --- caps: one row per coin, empty means no cap. The symbol is the visible label and the
    // field keeps its own accessible name.
    items.push(ui::section(t, t!("send_settings.limits")));
    let mut caps = ui::card(t).key("send-settings/limits").gap(0.0).child(
        text(t!("send_settings.limits_body"))
            .font(ui::CAPTION_LH)
            .color(t.muted)
            .w_full()
            .wrap(),
    );
    for (index, asset) in s.send_asset_order().into_iter().enumerate() {
        if index > 0 {
            caps = caps.child(ui::divider(t));
        }
        let label = format!("{} {}", asset.symbol(), t!("send_settings.limits"));
        caps = caps.child(
            row()
                .key(format!("send-settings/limit-row/{}", asset.symbol()))
                .w_full()
                .min_h(48.0)
                .gap(metrics::PAD)
                .center_y()
                .child(
                    el().size(28.0, 28.0)
                        .center()
                        .child(icons::asset_mark(asset, t.text)),
                )
                .child(
                    text(asset.symbol())
                        .font(ui::LABEL)
                        .color(t.text)
                        .w(48.0)
                        .truncate(),
                )
                .child(
                    TextInput::new(&s.send_settings.limits[asset.index()])
                        .placeholder(t!("send_settings.limit_placeholder"))
                        .label(label)
                        .width(None)
                        .height(40.0)
                        .input_mode(rune::InputMode::Decimal)
                        .on_edit(move |s: &mut State| {
                            &mut s.send_settings.limits[asset.index()]
                        })
                        .on_change(|s: &mut State, tx: &mut rune::Tx| {
                            s.send_limit_typed(tx.clock())
                        })
                        .on_submit(|s: &mut State, _tx: &mut rune::Tx| {
                            s.commit_send_settings()
                        })
                        .on_blur(|s: &mut State, _tx: &mut rune::Tx| {
                            s.commit_send_settings()
                        })
                        .build(&k)
                        .key(format!("send-settings/limit/{}", asset.symbol()))
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
    }
    items.push(caps);

    // --- Max shortcut: only the button is hidden; the amount field is still typed by hand.
    items.push(ui::section(t, t!("send_settings.max")));
    items.push(
        ui::card(t)
            .key("send-settings/max-card")
            .child(
                row()
                    .w_full()
                    .min_h(44.0)
                    .gap(metrics::PAD)
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(metrics::PAD)
                            .child(
                                text(t!("send_settings.max_label"))
                                    .font(ui::BODY)
                                    .color(t.text),
                            )
                            .child(
                                text(t!("send_settings.max_body"))
                                    .font(ui::CAPTION_LH)
                                    .color(t.muted)
                                    .w_full()
                                    .wrap(),
                            ),
                    )
                    .child(
                        Switch::new(s.send_settings.show_max)
                            .label(t!("send_settings.max_label"))
                            // The visible row already names it; the switch keeps the label for
                            // readers and automation only.
                            .hide_label()
                            .on_toggle(|s: &mut State| s.toggle_send_max())
                            .build(&k)
                            .key("send-settings/max"),
                    ),
            ),
    );

    // The cloud copy is best-effort: a failure leaves the local cache in place and says so once,
    // on the page that changed it. There is no retry loop; the next edit or launch tries again.
    if let Some(error) = s.settings_error {
        items.push(
            col()
                .w_full()
                .gap(metrics::PAD)
                .child(
                    text(t!("send_settings.cloud_failed"))
                        .font(ui::CAPTION_LH)
                        .color(t.danger)
                        .w_full()
                        .wrap(),
                )
                .child(
                    text(i18n::t(error))
                        .font(ui::CAPTION_LH)
                        .color(t.muted)
                        .w_full()
                        .wrap(),
                ),
        );
    }

    ui::swipe_back(ui::screen(
        s,
        "send-settings",
        t,
        top,
        ui::body(items),
        None,
    ))
}
