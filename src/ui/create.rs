//! Create form: name the wallet, then create its one key in the operating system's key vault.

use rune::{El, col, el, text};

use crate::app::State;
use crate::i18n;
use crate::t;
use crate::theme::{metrics, AppTheme};
use crate::ui;

pub fn create(s: &State, t: &AppTheme) -> El {
    let k = crate::theme::kit(t.dark);
    // While the key worker runs, leaving would orphan the record it is about to store.
    let top = ui::header(t, t!("create.title"), !s.create.working, None);

    let mut items: Vec<El> = Vec::new();
    items.push(
        col()
            .w_full()
            .gap(metrics::PAD)
            .child(ui::labelled(
                &k,
                t!("create.name_label"),
                ui::input_submit(
                    &k,
                    "create/name",
                    &s.create.name,
                    |s: &mut State| &mut s.create.name,
                    t!("create.name_placeholder"),
                    false,
                    |s: &mut State, _: &mut rune::Tx| {
                        if !s.create.working {
                            s.create_wallet();
                        }
                    },
                ),
            ))
            .child(error_text(t, s.create.error)),
    );
    items.push(
        ui::footer([ui::primary(
            t,
            if s.create.working {
                t!("common.working")
            } else {
                t!("create.vault_action")
            },
            "create/submit",
            !s.create.working,
            |s: &mut State| s.create_wallet(),
        )])
        .pt(metrics::PAD),
    );

    ui::screen(s, "create", t, top, ui::body(items), None)
}

fn error_text(t: &AppTheme, error: Option<&'static str>) -> El {
    match error {
        Some(key) => text(i18n::t(key))
            .font(ui::CAPTION_LH)
            .color(t.danger)
            .w_full()
            .wrap(),
        None => el(),
    }
}
