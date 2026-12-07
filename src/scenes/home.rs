use super::*;
use crate::app::*;
use crate::i18n;
use crate::model::*;
use rune::TextEdit;

pub(crate) fn scene_home(s: &mut State) {
    // Scenes are offline and deterministic: select the wallet directly instead of going through
    // `open_wallet`, which starts a live refresh.
    scene_wallets(s);
    s.selected = Some(0);
    s.screen = Screen::Home;
}

/// A wallet this session created, whose key has no backup yet: the prompt sits under the
/// balance card.
pub(crate) fn scene_home_backup_prompt(s: &mut State) {
    scene_home(s);
    s.backup_prompt = Some(s.wallets[0].address.clone());
}

pub(crate) fn scene_home_backup_prompt_ru(s: &mut State) {
    let locale = i18n::index_of("ru").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_home_backup_prompt(s);
}

pub(crate) fn scene_home_backup_prompt_hi(s: &mut State) {
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_home_backup_prompt(s);
}

pub(crate) fn scene_history_empty(s: &mut State) {
    scene_wallets(s);
    s.selected = Some(0);
    s.activity_loaded = true;
    s.open_history();
}

pub(crate) fn scene_history_end(s: &mut State) {
    scene_history(s);
    s.history.done = true;
    s.history.cursor = None;
}

pub(crate) fn scene_history_error(s: &mut State) {
    scene_history(s);
    s.history.loading = false;
    s.history.failed = true;
}

pub(crate) fn scene_tx_detail(s: &mut State) {
    scene_history(s);
    if let Some(transfer) = s.wallets[0].transfers.first().cloned() {
        s.open_tx_detail(transfer);
    }
}

pub(crate) fn scene_tx_detail_ru(s: &mut State) {
    let locale = i18n::index_of("ru").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_tx_detail(s);
}

pub(crate) fn scene_tx_detail_hi(s: &mut State) {
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_tx_detail(s);
}

pub(crate) fn scene_receive(s: &mut State) {
    scene_home(s);
    s.open_receive();
}

pub(crate) fn scene_transfers(s: &mut State, count: usize) {
    s.now = SCENE_NOW;
    let now = SCENE_NOW;
    // Older than the wallet, so the relative labels show hours and days rather than all "now".
    s.wallets[0].created_at = now - 30 * 24 * 3_600_000;
    s.wallets[0].transfers = (0..count)
        .map(|i| {
            let asset = match i % 3 {
                0 => Asset::Pol,
                1 => Asset::Usdt,
                _ => Asset::Usdc,
            };
            model::Transfer {
                hash: format!("0x{:064x}", i + 1),
                counterparty: format!("0x{:040x}", 0x1000 + i),
                asset,
                amount: (i as u128 + 1) * 10u128.pow(asset.decimals() as u32),
                at: now - i as i64 * 3_600_000,
                incoming: i % 2 == 0,
                confirmed: Some(true),
            }
        })
        .collect();
}

pub(crate) fn scene_home_activity(s: &mut State) {
    scene_home(s);
    scene_transfers(s, 6);
    s.activity_loaded = true;
    s.activity_cursor = Some(crate::chain::ActivityCursor {
        transactions: Some("scene".into()),
        token_transfers: None,
    });
}

pub(crate) fn scene_history(s: &mut State) {
    scene_wallets(s);
    scene_transfers(s, 12);
    s.selected = Some(0);
    // A scene never touches the network: mark the first page as already read and give it a
    // cursor so the snapshot shows the ordinary "Load more" state.
    s.activity_loaded = true;
    s.activity_cursor = Some(crate::chain::ActivityCursor {
        transactions: Some("scene".into()),
        token_transfers: None,
    });
    s.open_history();
}

pub(crate) fn scene_home_rename(s: &mut State) {
    scene_home(s);
    s.begin_rename();
}

pub(crate) fn scene_home_remove(s: &mut State) {
    scene_home(s);
    s.open_remove();
}

pub(crate) fn scene_home_remove_error(s: &mut State) {
    scene_home_remove(s);
    s.wallet_detail.remove_password = TextEdit::new("wrong password");
    s.wallet_detail.remove_error = Some("lock.wrong_password");
}
