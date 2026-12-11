use super::*;
use super::testkit::*;

#[test]
fn the_wallet_detail_lists_the_three_balances_in_one_card() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    tap(&mut rt, "menu/settings");
    settle(&mut rt);
    assert!(rt.find("subnav").is_none(), "顶部导航已删除");
    tap(&mut rt, "menu/wallet");

    let address = rt.state.wallets[0].address.clone();
    tap(&mut rt, &format!("wallet/{address}"));
    settle(&mut rt);
    assert_eq!(rt.state.screen, Screen::Home);
    assert!(rt.find("home/balance").is_some(), "余额卡是详情页的第一张卡");
    let pol = rt.presented("home/pol").expect("POL row").0;
    let usdt = rt.presented("home/usdt").expect("USDT row").0;
    let usdc = rt.presented("home/usdc").expect("USDC row").0;
    assert!(
        pol[1] < usdt[1] && usdt[1] < usdc[1],
        "three balance rows top to bottom: {pol:?} {usdt:?} {usdc:?}"
    );
    for gone in ["home/address", "home/copy", "home/refresh"] {
        assert!(rt.find(gone).is_none(), "{gone} is gone from the card");
    }
    tap(&mut rt, "home/receive");
    settle(&mut rt);
    assert_eq!(rt.state.screen, Screen::Receive);
    assert!(rt.find("receive/address/text").is_some());
    assert!(
        rt.find("home/keys").is_none(),
        "there is no owner list or threshold to show"
    );
    assert!(
        rt.presented("home/backup-cloud").is_none(),
        "there is no cloud backup action"
    );
}

#[test]
fn a_dust_token_balance_is_shown_instead_of_zero() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_home(&mut rt.state);
    // 100 base units is 0.0001 USDC: the amount the balance chip used to round down to "0".
    rt.state.wallet_mut().unwrap().balances[Asset::Usdc.index()] = 100;
    settle(&mut rt);
    let shown = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("home/usdc"))
        .and_then(|e| e.text.or(e.label))
        .unwrap_or_default();
    assert_eq!(shown, "0.0001");
}

#[test]
fn the_send_page_has_a_back_button_instead_of_a_tab() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_send(&mut rt.state);
    settle(&mut rt);
    assert!(rt.find("subnav").is_none(), "顶部导航已删除");
    assert!(rt.presented("header/back").is_some(), "转账页有返回按钮");

    tap(&mut rt, "header/back");
    assert_eq!(rt.state.screen, Screen::Home, "返回到钱包主页");
    assert!(rt.state.send.to.text.is_empty(), "返回时转账表单已重置");
}

#[test]
fn viewing_the_wallet_and_receive_needs_no_confirmation() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    let address = rt.state.wallets[0].address.clone();
    tap(&mut rt, &format!("wallet/{address}"));
    assert_eq!(rt.state.screen, Screen::Home);
    tap(&mut rt, "home/receive");
    assert_eq!(rt.state.screen, Screen::Receive);
    assert!(
        rt.presented("receive/sheet").is_none(),
        "收款是页面，不是弹框"
    );
    tap(&mut rt, "header/back");
    assert_eq!(rt.state.screen, Screen::Home);
}

#[test]
fn the_receive_page_shows_the_whole_address_as_one_line() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_home(&mut rt.state);
    settle(&mut rt);
    let address = rt
        .state
        .wallet()
        .map(|w| w.address.clone())
        .expect("a wallet");
    tap(&mut rt, "home/receive");
    assert_eq!(rt.state.screen, Screen::Receive);
    assert!(rt.find("receive/qr").is_some(), "二维码在收款页上");
    let shown = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("receive/address/text"))
        .and_then(|e| e.text.or(e.label))
        .unwrap_or_default();
    assert_eq!(
        shown, address,
        "the address is one unbroken string, wrapped by layout only when it has to be"
    );
}

/// The copy confirmation is a status the accessibility tree carries, not a decorative pill:
/// hiding its floating layer would take the announcement with it.
#[test]
fn the_copy_toast_reaches_assistive_technology() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_receive(&mut rt.state);
    settle(&mut rt);
    tap(&mut rt, "receive/copy");
    assert!(rt.state.toast.is_some(), "the copy reports itself");
    assert!(
        a11y_has(&rt, "toast"),
        "the copy confirmation stays in the accessibility tree"
    );
}

#[test]
fn a_rightward_swipe_is_the_back_button_on_receive_and_send() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_receive(&mut rt.state);
    settle(&mut rt);
    assert_eq!(rt.state.screen, Screen::Receive);

    swipe(&mut rt, (24.0, 360.0), (200.0, 364.0));
    assert_eq!(rt.state.screen, Screen::Home, "收款页鼠标右拖回到钱包详情");

    rt.state.open_receive();
    settle(&mut rt);
    swipe_touch(&mut rt, (24.0, 360.0), (200.0, 364.0));
    assert_eq!(rt.state.screen, Screen::Home, "收款页手指右滑回到钱包详情");

    rt.state.open_send();
    settle(&mut rt);
    assert_eq!(rt.state.screen, Screen::Send);
    swipe(&mut rt, (24.0, 80.0), (200.0, 84.0));
    assert_eq!(rt.state.screen, Screen::Home, "转账页鼠标右拖回到钱包详情");

    rt.state.open_send();
    settle(&mut rt);
    swipe_touch(&mut rt, (24.0, 80.0), (200.0, 84.0));
    assert_eq!(rt.state.screen, Screen::Home, "转账页手指右滑回到钱包详情");
}

#[test]
fn the_receive_qr_encodes_the_account_address() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_receive(&mut rt.state);
    settle(&mut rt);
    let address = rt
        .state
        .wallet()
        .map(|w| w.address.clone())
        .expect("a wallet");
    let cells = crate::ui::qr_cells(&address);
    assert!(cells.side >= 21, "二维码至少是 version 1：{}", cells.side);
    assert!(
        cells.dark.len() > 100,
        "地址数据填进了矩阵：{} 个深色模块",
        cells.dark.len()
    );
    // The top-left finder pattern must be intact, or a scanner will never lock on.
    for y in 0..7 {
        for x in 0..7 {
            let expected = x == 0
                || x == 6
                || y == 0
                || y == 6
                || (2..=4).contains(&x) && (2..=4).contains(&y);
            assert_eq!(cells.dark.contains(&(x, y)), expected, "定位角 ({x},{y})");
        }
    }
}

#[test]
fn the_detail_page_keeps_remove_reachable_after_scrolling() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_home(&mut rt.state);
    settle(&mut rt);
    for _ in 0..16 {
        rt.wheel(model::PHONE_W / 2.0, 400.0, -200.0);
        rt.frame(1.0 / 60.0);
    }
    for _ in 0..30 {
        if !rt.frame(1.0 / 60.0) {
            break;
        }
    }
    rt.settle_all();

    let remove = rt
        .presented("home/remove")
        .expect("remove row is mounted")
        .0;
    let menu = rt.presented("menu").expect("menu").0;
    let gap = menu[1] - (remove[1] + remove[3]);
    assert!(
        gap >= crate::theme::metrics::PAD,
        "remove row hugs the menu: gap {gap:.1}pt"
    );
}

#[test]
fn the_last_card_keeps_a_gap_above_the_bottom_menu_when_scrolled_down() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_settings_app(&mut rt.state);
    // The about card is the last thing in the scroll column.
    settle(&mut rt);

    // Scroll the body all the way down, the way a finger would.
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

    let card = rt
        .presented("as/about")
        .expect("the about card is mounted")
        .0;
    let menu = rt.presented("menu").expect("menu").0;
    let gap = menu[1] - (card[1] + card[3]);
    assert!(
        gap >= crate::theme::metrics::PAD,
        "the about card hugs the menu after scrolling: gap {gap:.1}pt, card {card:?}, menu {menu:?}"
    );
}

#[test]
fn the_home_name_row_starts_one_spacing_step_below_the_top() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_home(&mut rt.state);
    settle(&mut rt);

    // The body already pads by one step, so the title row must not add a second one: with no
    // desktop band the row starts exactly one step down, and with the band it starts one step
    // below the band's bottom edge.
    let band = rt.presented("window/titlebar").map_or(0.0, |(rect, _)| rect[1] + rect[3]);
    let name = rt.presented("home/name").expect("the name row").0;
    let gap = name[1] - band;
    assert!(
        (gap - crate::theme::metrics::PAD).abs() < 0.5,
        "the title row sits one spacing step below the top: gap {gap:.1}pt"
    );
}

#[test]
fn the_home_activity_see_all_opens_history() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    let now = state.now;
    state.wallets[0].transfers = vec![model::Transfer {
        hash: format!("0x{:064x}", 1),
        counterparty: State::TEST_RECIPIENT.into(),
        asset: Asset::Pol,
        amount: 1_000_000_000_000_000,
        at: now - 60_000,
        incoming: true,
        confirmed: Some(true),
    }];
    state.selected = Some(0);
    state.screen = Screen::Home;
    // Pretend the home refresh already landed, so opening history does not spawn a read.
    state.activity_loaded = true;
    state.activity_cursor = Some(crate::chain::ActivityCursor {
        transactions: Some("page-2".into()),
        token_transfers: None,
    });

    let mut rt = rt(state);
    rt.frame(0.0);
    tap(&mut rt, "home/activity-all");
    assert_eq!(rt.state.screen, Screen::History);
    assert!(rt.presented("header/back").is_some());
    assert!(rt.presented("history/load-more").is_some());
}

/// A transfer row is a button: it opens the same detail dialog from the home preview and the
/// history list, and the panel is centred at 90% of the phone's width (the app's `90vw`).
#[test]
fn tapping_a_transfer_opens_the_detail_dialog_centred_at_ninety_percent_width() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_home_activity(&mut rt.state);
    settle(&mut rt);
    let key = rt
        .elements()
        .into_iter()
        .filter_map(|element| element.key)
        .find(|key| key.starts_with("home/tx/"))
        .expect("a home transfer row");
    tap(&mut rt, &key);
    assert!(
        rt.state.tx_detail.is_some(),
        "the row opens the detail dialog"
    );

    let ([x, y, w, h], _) = rt.presented("tx-detail/panel").expect("the detail panel");
    assert!((w - model::PHONE_W * 0.9).abs() < 0.5, "panel width {w}");
    assert!(
        (x - (model::PHONE_W - w) / 2.0).abs() < 0.5,
        "panel is horizontally centred, x {x}"
    );
    assert!(
        (y + h / 2.0 - model::PHONE_H / 2.0).abs() < 0.5,
        "panel is vertically centred, y {y}, h {h}"
    );
    assert!(rt.presented("tx/address/copy").is_some());
    assert!(rt.presented("tx/hash/copy").is_some());
    assert!(rt.presented("tx/explorer").is_some());

    // A press inside the panel is not an outside press: copying keeps it open.
    tap(&mut rt, "tx/address/copy");
    assert!(
        rt.state.tx_detail.is_some(),
        "copying the address does not dismiss the dialog"
    );
    assert!(rt.presented("toast").is_some(), "the copy reports itself");

    tap(&mut rt, "tx/close");
    assert!(rt.state.tx_detail.is_none(), "Close dismisses the dialog");
}

/// The name row's edit button opens the rename dialog in the same panel as the transfer
/// detail (90% wide, centred), and Save writes the name through the one commit path.
#[test]
fn the_edit_button_opens_the_rename_dialog_in_the_transfer_detail_panel() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_home(&mut rt.state);
    settle(&mut rt);
    assert!(
        rt.presented("rename-dialog").is_none(),
        "the dialog is closed until the edit button is pressed"
    );

    tap(&mut rt, "home/rename");
    assert!(
        rt.state.wallet_detail.renaming,
        "the edit button opens the dialog"
    );
    let ([x, y, w, h], _) = rt
        .presented("rename-dialog/panel")
        .expect("the rename panel");
    assert!((w - model::PHONE_W * 0.9).abs() < 0.5, "panel width {w}");
    assert!(
        (x - (model::PHONE_W - w) / 2.0).abs() < 0.5,
        "panel is horizontally centred, x {x}"
    );
    assert!(
        (y + h / 2.0 - model::PHONE_H / 2.0).abs() < 0.5,
        "panel is vertically centred, y {y}, h {h}"
    );
    assert!(rt.presented("home/rename-input").is_some());

    rt.state.wallet_detail.rename = TextEdit::new("Daily");
    settle(&mut rt);
    tap(&mut rt, "home/rename-save");
    assert!(
        !rt.state.wallet_detail.renaming,
        "Save dismisses the dialog"
    );
    assert_eq!(rt.state.wallet().map(|wallet| wallet.name.as_str()), Some("Daily"));
}

/// Return in the rename field is Save, not a dead key: the field owns Return while focused.
#[test]
fn return_in_the_rename_field_saves_the_name() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_home(&mut rt.state);
    settle(&mut rt);
    tap(&mut rt, "home/rename");
    rt.state.wallet_detail.rename = TextEdit::new("Daily");
    settle(&mut rt);
    tap(&mut rt, "home/rename-input");
    rt.key(rune::KeyEvent {
        key: rune::Key::Enter,
        mods: Default::default(),
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert!(
        !rt.state.wallet_detail.renaming,
        "Return saves and dismisses the dialog"
    );
    assert_eq!(rt.state.wallet().map(|wallet| wallet.name.as_str()), Some("Daily"));
}

#[test]
fn history_loads_older_pages_until_the_cursor_is_exhausted() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    let now = state.now;
    let transfers: Vec<_> = (0..5)
        .map(|i| model::Transfer {
            hash: format!("0x{:064x}", 100 + i),
            counterparty: format!("0x{:040x}", i),
            asset: Asset::Pol,
            amount: 1_000,
            at: now - i as i64 * 60_000,
            incoming: i % 2 == 0,
            confirmed: Some(true),
        })
        .collect();
    state.chain = std::sync::Arc::new(crate::chain::FakeChain {
        activity: transfers,
        activity_page_size: Some(2),
        ..Default::default()
    });
    state.selected = Some(0);
    state.screen = Screen::Home;
    state.open_history();
    let mut rt = rt(state);

    // The first page was requested when history opened.
    advance(&mut rt, 1.0);
    assert_eq!(rt.state.history.transfers.len(), 2);
    assert!(!rt.state.history.done);

    tap(&mut rt, "history/load-more");
    advance(&mut rt, 1.0);
    assert_eq!(rt.state.history.transfers.len(), 4);
    assert!(!rt.state.history.done);

    tap(&mut rt, "history/load-more");
    advance(&mut rt, 1.0);
    assert_eq!(rt.state.history.transfers.len(), 5);
    assert!(rt.state.history.done, "the last page ends the cursor");
    assert!(
        rt.presented("history/load-more").is_none(),
        "no button offers a page that does not exist"
    );
    assert!(
        rt.state
            .history
            .transfers
            .windows(2)
            .all(|pair| pair[0].at >= pair[1].at),
        "the accumulated history stays newest first"
    );
}
