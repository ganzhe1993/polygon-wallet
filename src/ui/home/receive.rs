use rune::{Align, El, TextStyle, col, row, text};
use crate::app::{State};
use crate::t;
use crate::theme::{AppTheme, metrics};
use crate::ui::{self, icons};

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
