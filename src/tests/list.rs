use super::*;
use super::testkit::*;
use crate::remote::Remote as _;

#[test]
fn a_fresh_app_starts_with_an_empty_wallet_list() {
    let _locale = i18n::test_guard();
    let rt = rt(State::default());
    assert!(
        rt.state.wallets.is_empty(),
        "a fresh app ships with no wallets"
    );
    assert!(
        rt.presented("list/count").is_none(),
        "there is no wallet count note"
    );
    assert!(
        rt.presented("list/new").is_some(),
        "the empty list still offers New"
    );
    assert!(
        rt.presented("list/search").is_some(),
        "the search box keeps its place on an empty list"
    );
}

#[test]
fn the_entry_strip_starts_with_new_and_gives_the_rest_to_search() {
    let _locale = i18n::test_guard();
    let rt = rt(State::with_fixtures());
    let actions = rt.presented("list/actions").expect("actions row").0;
    let new = rt.presented("list/new").expect("new wallet button").0;
    let search = rt.presented("list/search").expect("search box").0;

    assert!(
        rt.presented("list/count").is_none(),
        "the wallet count note is gone"
    );
    assert!(
        new[2] < 120.0,
        "the action hugs its label, not half the phone: {new:?}"
    );
    assert!(
        (new[0] - actions[0]).abs() < 1.0,
        "New sits at the row's left edge: {new:?} vs {actions:?}"
    );
    assert!(
        search[0] >= new[0] + new[2] - 0.5,
        "the search box follows New: {search:?} vs {new:?}"
    );
    let edit = rt.presented("list/edit").expect("edit button").0;
    assert!(
        search[0] + search[2] <= edit[0] + 0.5,
        "the edit button follows the search box: {search:?} vs {edit:?}"
    );
    assert!(
        (edit[0] + edit[2] - (actions[0] + actions[2])).abs() < 1.0,
        "the edit button ends at the row's right edge: {edit:?} vs {actions:?}"
    );
    assert!(
        (search[1] + search[3] / 2.0 - (new[1] + new[3] / 2.0)).abs() < 2.0,
        "search and New share one line: {search:?} vs {new:?}"
    );
}

#[test]
fn the_empty_list_keeps_the_same_entry_strip() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_list_empty(&mut rt.state);
    settle(&mut rt);
    assert!(
        rt.presented("list/count").is_none(),
        "no wallets, no count note"
    );
    let actions = rt.presented("list/actions").expect("actions row").0;
    let new = rt.presented("list/new").expect("new wallet button").0;
    let search = rt.presented("list/search").expect("search box").0;
    assert!(
        (new[0] - actions[0]).abs() < 1.0,
        "the empty list still starts with New on the left: {new:?} vs {actions:?}"
    );
    let edit = rt.presented("list/edit").expect("edit button").0;
    assert!(
        search[0] + search[2] <= edit[0] + 0.5,
        "the empty list keeps the edit button after the search box: {search:?} vs {edit:?}"
    );
    assert!(
        (edit[0] + edit[2] - (actions[0] + actions[2])).abs() < 1.0,
        "the edit button still ends at the right edge: {edit:?} vs {actions:?}"
    );
}

#[test]
fn the_edit_mode_list_scrolls_with_the_wheel() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_list_many(&mut rt.state);
    // Enough rows to overflow the phone's list viewport.
    let template = rt.state.wallets[0].clone();
    for index in 4..14 {
        let mut wallet = template.clone();
        wallet.address = format!("0x{index:040x}");
        wallet.name = format!("Wallet {index}");
        wallet.order = index as i64;
        rt.state.wallets.push(wallet);
    }
    settle(&mut rt);
    tap(&mut rt, "list/edit");
    settle(&mut rt);

    let probe = rt.state.wallets[6].address.clone();
    let key = format!("wallet/{probe}");
    let before = rt.presented(&key).expect("a row in view").0[1];
    rt.wheel(model::PHONE_W / 2.0, 420.0, -240.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    rt.frame(0.0);
    let after = rt.presented(&key).expect("the row stays in view").0[1];
    assert!(
        after < before - 40.0,
        "the edit-mode list must scroll like the browsing list: {before} -> {after}"
    );
}

#[test]
fn the_wallet_list_scrolls_up_to_the_bottom_menu() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_list_many(&mut rt.state);
    // Enough rows to overflow the phone's list viewport.
    let template = rt.state.wallets[0].clone();
    for index in 4..14 {
        let mut wallet = template.clone();
        wallet.address = format!("0x{index:040x}");
        wallet.name = format!("Wallet {index}");
        wallet.order = index as i64;
        rt.state.wallets.push(wallet);
    }
    settle(&mut rt);

    let menu = rt.presented("menu").expect("the bottom menu").0;
    let last = format!("wallet/{}", rt.state.wallets.last().unwrap().address);

    // The scrolling viewport reaches the menu: a row that scrolls past its edge is clipped
    // by the menu itself, not by an empty strip of background above it.
    rt.wheel(model::PHONE_W / 2.0, 420.0, -4000.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    rt.frame(0.0);
    let results = rt.presented("list/results").expect("the browsing list").0;
    assert!(
        (results[1] + results[3] - menu[1]).abs() < 0.5,
        "the browsing list ends at the menu: {results:?} vs {menu:?}"
    );
    // Its trailing inset lives inside the scrolled content, so the last row stops above the
    // menu instead of running under it.
    let card = rt.presented(&last).expect("the last card").0;
    assert!(
        card[1] + card[3] <= menu[1] - crate::theme::metrics::PAD,
        "the last card keeps its bottom inset above the menu: {card:?} vs {menu:?}"
    );

    // Reorder mode scrolls the same viewport, not a list-owned one that would stop short.
    tap(&mut rt, "list/edit");
    settle(&mut rt);
    rt.wheel(model::PHONE_W / 2.0, 420.0, -4000.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    rt.frame(0.0);
    let scroll = rt.presented("list/scroll").expect("the reorder viewport").0;
    assert!(
        (scroll[1] + scroll[3] - menu[1]).abs() < 0.5,
        "the reorder list ends at the menu: {scroll:?} vs {menu:?}"
    );
    let card = rt.presented(&last).expect("the last card").0;
    assert!(
        card[1] + card[3] <= menu[1] - crate::theme::metrics::PAD,
        "the last reorder row keeps its bottom inset above the menu: {card:?} vs {menu:?}"
    );
}

#[test]
fn the_reorder_controls_stay_hidden_until_the_edit_button() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_list_many(&mut rt.state);
    settle(&mut rt);
    let address = rt.state.wallets[0].address.clone();
    let card = format!("wallet/{address}");
    let top = format!("wallet/{address}/top");

    assert!(
        rt.presented(&top).is_none(),
        "browsing draws no move-to-top shortcut"
    );

    tap(&mut rt, "list/edit");
    settle(&mut rt);
    assert!(
        rt.presented(&top).is_some(),
        "edit mode draws the reorder controls"
    );
    tap(&mut rt, &card);
    assert_eq!(
        rt.state.screen,
        Screen::List,
        "a card does not open its wallet while reordering"
    );

    tap(&mut rt, "list/edit");
    settle(&mut rt);
    assert!(
        rt.presented(&top).is_none(),
        "leaving edit mode takes the controls away"
    );
    tap(&mut rt, &card);
    assert_eq!(rt.state.screen, Screen::Home, "browsing opens the wallet again");
}

#[test]
fn the_move_to_top_button_takes_a_wallet_to_the_first_slot() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_list_many(&mut rt.state);
    settle(&mut rt);

    let address = rt.state.wallets[2].address.clone();
    assert_eq!(rt.state.wallets[2].name, "Savings");
    assert!(
        rt.presented(&format!("wallet/{address}/top")).is_none(),
        "the shortcut is not drawn while browsing"
    );
    tap(&mut rt, "list/edit");
    settle(&mut rt);
    tap(&mut rt, &format!("wallet/{address}/top"));

    assert_eq!(rt.state.screen, Screen::List, "the shortcut does not open it");
    assert_eq!(
        rt.state.wallets[0].address, address,
        "Savings is the first card"
    );
    assert_eq!(rt.state.wallets.len(), 4, "nothing is dropped");
    assert_eq!(
        rt.state
            .wallets
            .iter()
            .map(|wallet| wallet.order)
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 3],
        "the positions are rewritten as plain ranks, with no pin flag"
    );
    let actions = rt.presented("list/actions").expect("actions row").0;
    let first = rt
        .presented(&format!("wallet/{address}"))
        .expect("the moved card")
        .0;
    assert!(
        first[1] >= actions[1] + actions[3],
        "the moved card is the first one under the strip: {first:?} vs {actions:?}"
    );
}

#[test]
fn the_search_filters_the_list_by_name_or_address() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_list_many(&mut rt.state);
    settle(&mut rt);

    let daily = rt.state.wallets[0].address.clone();
    let ops = rt.state.wallets[1].address.clone();
    let savings = rt.state.wallets[2].address.clone();
    type_into(&mut rt, "list/search", "ops");
    assert!(
        rt.presented(&format!("wallet/{ops}")).is_some(),
        "the matching name is drawn"
    );
    assert!(
        rt.presented(&format!("wallet/{daily}")).is_none(),
        "non-matching names are filtered out"
    );
    assert!(
        rt.presented("list/search-empty").is_none(),
        "a hit is not the empty result"
    );

    rt.state.search = TextEdit::new("0033");
    settle(&mut rt);
    assert!(
        rt.presented(&format!("wallet/{savings}")).is_some(),
        "an address fragment finds its wallet"
    );
    assert!(
        rt.presented(&format!("wallet/{ops}")).is_none(),
        "the previous query is gone"
    );

    rt.state.search = TextEdit::new("zzz");
    settle(&mut rt);
    assert!(
        rt.presented("list/search-empty").is_some(),
        "no hit draws the empty result"
    );
    assert!(
        rt.presented("list/empty").is_none(),
        "an empty search result is not an empty wallet list"
    );
}

#[test]
fn the_search_clear_button_empties_the_query_and_brings_every_wallet_back() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_list_many(&mut rt.state);
    settle(&mut rt);
    let daily = rt.state.wallets[0].address.clone();

    assert!(
        rt.presented("list/search-clear").is_none(),
        "an empty search box has nothing to clear"
    );
    type_into(&mut rt, "list/search", "ops");
    assert!(
        rt.presented(&format!("wallet/{daily}")).is_none(),
        "the query filters the list before the clear button is used"
    );
    assert!(
        rt.presented("list/search-clear").is_some(),
        "a query offers the clear button"
    );

    tap(&mut rt, "list/search-clear");
    assert!(rt.state.search.text.is_empty(), "the query is gone");
    assert_eq!(
        rt.presented_focus_key(),
        Some("input"),
        "clearing keeps the caret in the search field, so typing can start again"
    );
    // The control fades out with the tree's default leave motion; one more settled frame lands
    // the exit so the presented key is really gone.
    settle(&mut rt);
    assert!(
        rt.presented("list/search-clear").is_none(),
        "the clear button leaves with the query it cleared"
    );
    assert!(
        rt.presented(&format!("wallet/{daily}")).is_some(),
        "every wallet is back after clearing the search"
    );
}

#[test]
fn dragging_a_card_rewrites_the_saved_order() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_list_many(&mut rt.state);
    settle(&mut rt);

    tap(&mut rt, "list/edit");
    settle(&mut rt);
    let first = rt.state.wallets[0].address.clone();
    let second = rt.state.wallets[1].address.clone();
    let first_rect = rt
        .presented(&format!("wallet/{first}"))
        .expect("first card")
        .0;
    let second_rect = rt
        .presented(&format!("wallet/{second}"))
        .expect("second card")
        .0;
    // Start on the name (away from the move-to-top button), travel past the second card's
    // midpoint, and release: the card lands after it.
    let x = first_rect[0] + 44.0;
    swipe(
        &mut rt,
        (x, first_rect[1] + first_rect[3] / 2.0),
        (x, second_rect[1] + second_rect[3] * 0.8),
    );

    let ids: Vec<&str> = rt
        .state
        .wallets
        .iter()
        .map(|wallet| wallet.address.as_str())
        .collect();
    assert_eq!(
        ids,
        vec![second.as_str(), first.as_str(), rt.state.wallets[2].address.as_str(), rt.state.wallets[3].address.as_str()],
        "the dragged card moved one slot down"
    );
    assert_eq!(
        rt.state
            .wallets
            .iter()
            .map(|wallet| wallet.order)
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 3],
        "the ranks are contiguous after a drop"
    );
}

#[test]
fn a_reorder_is_written_to_the_cloud_rows() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    let vault = crate::keystore::memory();
    let cloud = crate::remote::memory();
    crate::keys::bind(&*vault, &*cloud, TEST_APP_PASSWORD).unwrap();
    let master = crate::keys::master(&*vault, &*cloud).unwrap();
    let first = crate::keys::create_wallet(&*cloud, &master, "First", 0).unwrap();
    let second = crate::keys::create_wallet(&*cloud, &master, "Second", 1).unwrap();
    state.vault = Some(vault);
    state.remote = Some(cloud.clone());
    state.wallets = vec![
        model::Wallet {
            address: first,
            name: "First".into(),
            created_at: 0,
            order: 0,
            balances: [0; 3],
            transfers: Vec::new(),
        },
        model::Wallet {
            address: second,
            name: "Second".into(),
            created_at: 0,
            order: 1,
            balances: [0; 3],
            transfers: Vec::new(),
        },
    ];

    state.move_wallet(0, 1);
    state.flush_persist();

    let mut saved = cloud
        .wallets()
        .unwrap()
        .into_iter()
        .map(|row| {
            let profile =
                crate::keys::open_profile(&master, &row.address, &row.profile).unwrap();
            crate::store::decode(&row.address, &profile).unwrap()
        })
        .collect::<Vec<_>>();
    saved.sort_by_key(|wallet| wallet.order);
    assert_eq!(
        saved.iter().map(|wallet| wallet.name.as_str()).collect::<Vec<_>>(),
        vec!["Second", "First"],
        "the swapped ranks are in the sealed profiles, not only on screen"
    );
}

#[test]
fn the_empty_list_waits_for_the_cloud_read_to_answer() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_list_empty(&mut rt.state);
    rt.state.loading = true;
    settle(&mut rt);
    assert!(
        rt.presented("list/loading").is_some(),
        "the read in flight is the status line"
    );
    assert!(
        rt.presented("list/loading-mark").is_some(),
        "the in-flight read draws the app mark, not an empty list"
    );
    assert!(
        rt.presented("list/empty").is_none(),
        "no conclusion is drawn while the read is in flight"
    );

    rt.state.loading = false;
    rt.state.cloud_error = Some("cloud.err_network");
    settle(&mut rt);
    assert!(
        rt.presented("list/cloud").is_some(),
        "a failed read is what the screen shows"
    );
    assert!(
        rt.presented("list/empty").is_none(),
        "a failed read is not an empty list"
    );

    rt.state.cloud_error = None;
    settle(&mut rt);
    assert!(
        rt.presented("list/empty").is_some(),
        "an answered empty read is the empty state"
    );
    assert!(
        rt.presented("list/loading").is_none(),
        "the status line goes away once the answer is in"
    );
    assert!(
        rt.presented("list/loading-mark").is_none(),
        "the mark leaves with it"
    );
}

#[test]
fn the_entry_action_sits_above_the_wallet_cards() {
    let _locale = i18n::test_guard();
    let rt = rt(State::with_fixtures());
    let actions = rt.presented("list/actions").expect("actions row").0;
    let first = rt
        .presented(&format!("wallet/{}", rt.state.wallets[0].address))
        .expect("first wallet card")
        .0;
    assert!(
        actions[1] + actions[3] <= first[1] + 0.5,
        "new must be the first row: {actions:?} vs {first:?}"
    );
}

#[test]
fn tapping_the_active_menu_entry_raises_that_page_to_the_top() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_settings_app(&mut rt.state);
    // The settings page is short on a full phone; a shorter viewport makes the same page
    // scroll, which is the state this test needs.
    rt.set_viewport((model::PHONE_W, 500.0), 2.0);
    settle(&mut rt);
    let about_top = rt.presented("as/about").expect("about card").0[1];

    // Scroll the settings page down, then tap its own bottom entry.
    for _ in 0..12 {
        rt.wheel(model::PHONE_W / 2.0, 400.0, -200.0);
        rt.frame(1.0 / 60.0);
    }
    for _ in 0..30 {
        if !rt.frame(1.0 / 60.0) {
            break;
        }
    }
    rt.settle_all();
    rt.frame(0.0);
    let scrolled = rt.presented("as/about").expect("about card").0[1];
    assert!(
        scrolled < about_top - 20.0,
        "the settings page really scrolled: {scrolled} vs {about_top}"
    );

    tap(&mut rt, "menu/settings");
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    rt.frame(0.0);

    assert_eq!(
        rt.state.screen,
        Screen::AppSettings,
        "the active menu keeps its page"
    );
    let again = rt.presented("as/about").expect("about card").0[1];
    assert!(
        (again - about_top).abs() < 2.0,
        "tapping the active entry raises the page: {again} vs {about_top}"
    );
}

#[test]
fn tapping_a_card_opens_that_wallet_without_asking_for_anything() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    let address = rt.state.wallets[0].address.clone();
    tap(&mut rt, &format!("wallet/{address}"));
    assert_eq!(rt.state.screen, Screen::Home);
    assert_eq!(rt.state.selected, Some(0));
    assert_eq!(rt.state.wallet().map(|w| w.name.as_str()), Some("Test"));
    assert!(
        rt.presented("unlock/submit").is_none(),
        "no password gate exists on the way in"
    );
}

#[test]
fn the_wallet_entries_return_to_the_wallet_list() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_home(&mut rt.state);
    settle(&mut rt);

    assert!(rt.find("subnav").is_none(), "顶部导航已删除");

    tap(&mut rt, "menu/wallet");
    assert_eq!(
        rt.state.screen,
        Screen::List,
        "底部「钱包」回到钱包列表首页"
    );
    assert_eq!(rt.state.selected, Some(0), "保留当前钱包");
}

/// Frames until every card balance batch has answered. The read runs on a worker thread, so a
/// fixed frame count is not enough; the warm-up lets the first on-screen reports turn into
/// requests before the wait looks for an empty queue.
fn wait_cards(rt: &mut Runtime<State>) {
    // Past the rest window first: a report only becomes a request once the scroll has stopped.
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline && rt.state.cards_pending() {
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
}

/// A list of twelve wallets, all with the fixture's zero balances, and a chain double that
/// answers the same two token balances for every address it is asked about. The double is
/// returned too, so a test can read the batches the list actually sent.
fn scene_list_of(
    wallets: usize,
    token_balances: Option<[u128; 2]>,
) -> (State, std::sync::Arc<crate::chain::FakeChain>) {
    let mut state = State::with_fixtures();
    let fake = std::sync::Arc::new(crate::chain::FakeChain {
        token_balances,
        ..Default::default()
    });
    state.chain = fake.clone() as std::sync::Arc<dyn crate::chain::Chain>;
    let template = state.wallets[0].clone();
    for index in 1..wallets {
        let mut wallet = template.clone();
        wallet.address = format!("0x{:040x}", index + 1);
        wallet.name = format!("Wallet {index}");
        wallet.order = index as i64;
        // Already in saved order, which is the order the list draws.
        state.wallets.push(wallet);
    }
    debug_assert_eq!(state.wallets.len(), wallets.max(1));
    (state, fake)
}

/// The batches the list sent so far, as the address lists they covered.
fn card_batches(fake: &std::sync::Arc<crate::chain::FakeChain>) -> Vec<Vec<String>> {
    fake.token_balances_batches
        .lock()
        .expect("the batch log")
        .clone()
}

#[test]
fn the_list_reads_balances_for_the_cards_on_screen_only() {
    let _locale = i18n::test_guard();
    let (state, fake) = scene_list_of(12, Some([1_000_000, 2_000_000]));
    let mut rt = rt(state);
    wait_cards(&mut rt);

    let batches = card_batches(&fake);
    assert!(!batches.is_empty(), "the cards on screen are read");
    assert!(
        batches.len() <= 3,
        "a screen is at most three requests: {batches:?}"
    );
    assert!(
        batches.iter().all(|batch| batch.len() <= 4),
        "a request covers at most four wallets: {batches:?}"
    );

    let usdt = |rt: &Runtime<State>, index: usize| {
        rt.state.wallets[index].balances[Asset::Usdt.index()]
    };
    let read: Vec<usize> = (0..rt.state.wallets.len())
        .filter(|index| usdt(&rt, *index) > 0)
        .collect();
    assert!(
        read.len() >= 2 && read.len() < rt.state.wallets.len(),
        "the screen reads some rows, never the whole list: {read:?}"
    );
    assert_eq!(
        read,
        (0..read.len()).collect::<Vec<_>>(),
        "the rows read are the ones at the top of the saved order"
    );
    assert_eq!(
        rt.state.wallets[0].balances[Asset::Usdc.index()],
        2_000_000,
        "both token balances land, in card order"
    );

    // A row below the fold costs nothing until it is scrolled into view.
    let last = rt.state.wallets.len() - 1;
    assert_eq!(usdt(&rt, last), 0, "the last row was not asked for");
    rt.wheel(model::PHONE_W / 2.0, 420.0, -4000.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    wait_cards(&mut rt);
    assert_eq!(
        usdt(&rt, last),
        1_000_000,
        "a row that scrolls into view is read then"
    );
    assert!(
        card_batches(&fake).len() > batches.len(),
        "scrolling sends one more batch for the rows it revealed"
    );
    assert!(
        !rt.state.cards_pending(),
        "the list goes quiet with no read left in flight"
    );
}

#[test]
fn a_fast_scroll_reads_where_it_stops_not_every_row_it_passes() {
    let _locale = i18n::test_guard();
    let (state, fake) = scene_list_of(40, Some([1_000_000, 2_000_000]));
    let mut rt = rt(state);
    wait_cards(&mut rt);
    let entered = card_batches(&fake).len();

    // A long fling: one wheel tick per frame, so the scroll never rests for the quarter second
    // a report needs to become a request. Only the screen it stops on is worth reading.
    for _ in 0..40 {
        rt.wheel(model::PHONE_W / 2.0, 420.0, -300.0);
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    wait_cards(&mut rt);

    // Without the rest window this same fling sends eight batches; one per screenful it passes.
    let crossed = card_batches(&fake).len() - entered;
    assert!(
        crossed <= 4,
        "a fling reads where it rests, not every row it crosses: {crossed} batches"
    );
}

#[test]
fn a_list_left_open_reads_the_cards_again_about_once_a_minute() {
    let _locale = i18n::test_guard();
    let (state, fake) = scene_list_of(12, Some([1_000_000, 2_000_000]));
    let mut rt = rt(state);
    wait_cards(&mut rt);
    let entered = card_batches(&fake).len();
    assert!(entered > 0, "the list was read once to begin with");

    // Nothing new comes on screen, so only the periodic look can add a batch. One-second
    // frames move the clock without spending sixty frames on a minute.
    for _ in 0..62 {
        rt.frame(1.0);
    }
    wait_cards(&mut rt);
    assert!(
        card_batches(&fake).len() > entered,
        "a list left open re-reads the cards on screen"
    );
}

#[test]
fn opening_a_wallet_and_coming_back_keeps_the_list_quiet() {
    let _locale = i18n::test_guard();
    let (state, fake) = scene_list_of(12, Some([1_000_000, 2_000_000]));
    let mut rt = rt(state);
    wait_cards(&mut rt);
    let first = card_batches(&fake).len();
    assert!(first > 0, "the list was read once to begin with");

    // The wallet page has its own refresh; coming back re-reports every card, and the
    // freshness window is what keeps that from reading the list again.
    let address = rt.state.wallets[0].address.clone();
    for _ in 0..3 {
        tap(&mut rt, &format!("wallet/{address}"));
        settle(&mut rt);
        rt.state.back();
        settle(&mut rt);
    }
    wait_cards(&mut rt);
    assert_eq!(
        card_batches(&fake).len(),
        first,
        "a wallet opened and closed three times reads the list once"
    );
}

#[test]
fn flipping_between_the_list_and_settings_keeps_fresh_numbers() {
    let _locale = i18n::test_guard();
    let (state, fake) = scene_list_of(12, Some([1_000_000, 2_000_000]));
    let mut rt = rt(state);
    wait_cards(&mut rt);
    let first = card_batches(&fake).len();
    assert!(first > 0, "the list was read once to begin with");

    // The two pages are rebuilt on every switch, so every card reports again on the way back:
    // the 20 s freshness window is what keeps that from turning into a request per flip.
    for _ in 0..3 {
        tap(&mut rt, "menu/settings");
        settle(&mut rt);
        tap(&mut rt, "menu/wallet");
        settle(&mut rt);
    }
    wait_cards(&mut rt);
    assert_eq!(
        card_batches(&fake).len(),
        first,
        "coming back to a list read seconds ago costs nothing"
    );
}

#[test]
fn a_failed_card_read_keeps_the_balance_already_on_screen() {
    let _locale = i18n::test_guard();
    let (mut state, _fake) = scene_list_of(12, None);
    state.wallets[0].balances = [0, 7_000_000, 9_000_000];
    let mut rt = rt(state);
    wait_cards(&mut rt);
    assert_eq!(
        rt.state.wallets[0].balances,
        [0, 7_000_000, 9_000_000],
        "a refused read is not a zero balance"
    );
    assert!(
        !rt.state.cards_pending(),
        "the worker answered and nothing is left to wait for"
    );
}

