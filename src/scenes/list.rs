use super::*;
use crate::app::*;
use crate::i18n;
use rune::TextEdit;

pub(crate) fn scene_list(s: &mut State) {
    scene_wallets(s);
}

pub(crate) fn scene_list_empty(s: &mut State) {
    s.is_scene = true;
    s.lock.stage = LockStage::Unlocked;
    s.ready = true;
    s.wallets.clear();
}

pub(crate) fn scene_list_loading(s: &mut State) {
    scene_list_empty(s);
    s.loading = true;
}

/// Four wallets in a saved order, so the list's drag affordance, the move-to-top shortcut and
/// the count + search + New strip have something real to lay out.
pub(crate) fn scene_list_many(s: &mut State) {
    s.is_scene = true;
    s.lock.stage = LockStage::Unlocked;
    s.ready = true;
    s.now = SCENE_NOW;
    let now = SCENE_NOW;
    let wallet = |order: i64, name: &str, tail: &str, balances: [u128; 3]| model::Wallet {
        address: format!("0x00000000000000000000000000000000000000{tail}"),
        name: name.into(),
        created_at: now - order * 1_000,
        order,
        balances,
        transfers: Vec::new(),
    };
    s.wallets = vec![
        wallet(0, "Daily", "11", [0, 1_240_000, 500_000]),
        wallet(1, "Ops", "22", [0, 12_000, 0]),
        wallet(2, "Savings", "33", [0, 0, 4_500_000]),
        wallet(3, "Cold storage", "44", [0, 0, 0]),
    ];
}

pub(crate) fn scene_list_edit(s: &mut State) {
    scene_list_many(s);
    s.list_edit = true;
}

pub(crate) fn scene_list_many_ru(s: &mut State) {
    scene_list_many(s);
    let locale = i18n::index_of("ru").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
}

pub(crate) fn scene_list_many_hi(s: &mut State) {
    scene_list_many(s);
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
}

pub(crate) fn scene_list_search(s: &mut State) {
    scene_list_many(s);
    s.search = TextEdit::new("ops");
}

pub(crate) fn scene_list_search_none(s: &mut State) {
    scene_list_many(s);
    s.search = TextEdit::new("zzz");
}
