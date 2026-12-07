use super::*;
use super::testkit::*;
use crate::remote::Remote as _;

const WAIT: std::time::Duration = std::time::Duration::from_secs(20);

fn wait_settings(rt: &mut Runtime<State>) {
    let deadline = std::time::Instant::now() + WAIT;
    while !rt.state.settings_idle() && std::time::Instant::now() < deadline {
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
}

#[test]
fn usdt_opens_first_and_pol_last() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    rt.state.open_send();
    settle(&mut rt);
    assert_eq!(
        rt.state.send_asset_order(),
        [Asset::Usdt, Asset::Usdc, Asset::Pol]
    );
    assert_eq!(
        rt.state.send.asset,
        Asset::Usdt,
        "the first row is the selected coin as well as the first tab"
    );
    let ([ux, _, _, _], _) = rt.presented("send/asset/USDT").expect("USDT tab");
    let ([cx, _, _, _], _) = rt.presented("send/asset/USDC").expect("USDC tab");
    let ([px, _, _, _], _) = rt.presented("send/asset/POL").expect("POL tab");
    assert!(ux < cx && cx < px, "the tabs follow the saved order");
}

#[test]
fn the_send_page_edit_button_opens_the_transfer_settings_and_a_move_keeps() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    rt.state.open_send();
    settle(&mut rt);
    let ([hx, hy, hw, hh], _) = rt.presented("header").expect("标题栏");
    let ([ex, ey, ew, eh], _) = rt.presented("send/edit").expect("转账设置按钮");
    assert!(ex > hx + hw / 2.0, "设置按钮在标题栏右半边");
    assert!(ex + ew <= hx + hw, "设置按钮没有伸出标题栏");
    assert!(ey >= hy && ey + eh <= hy + hh, "设置按钮与标题栏同高");
    tap(&mut rt, "send/edit");
    assert_eq!(rt.state.screen, Screen::SendSettings);
    assert!(rt.presented("send-settings/order").is_some());
    assert!(rt.presented("send-settings/limit/USDT").is_some());
    assert!(rt.presented("send-settings/max").is_some());

    rt.state.move_send_asset(2, 0);
    settle(&mut rt);
    assert_eq!(
        rt.state.send_asset_order(),
        [Asset::Pol, Asset::Usdt, Asset::Usdc]
    );
    tap(&mut rt, "header/back");
    assert_eq!(rt.state.screen, Screen::Send);
    let ([px, _, _, _], _) = rt.presented("send/asset/POL").expect("POL tab");
    let ([ux, _, _, _], _) = rt.presented("send/asset/USDT").expect("USDT tab");
    assert!(px < ux, "the drawn tabs use the saved order");
}

#[test]
fn the_max_button_can_be_hidden_without_hiding_the_amount_field() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    rt.state.open_send();
    settle(&mut rt);
    assert!(rt.presented("send/max").is_some());

    rt.state.open_send_settings();
    settle(&mut rt);
    tap(&mut rt, "send-settings/max");
    assert!(!rt.state.send_settings.show_max);
    rt.state.back();
    settle(&mut rt);
    assert!(rt.presented("send/max").is_none(), "the shortcut is hidden");
    assert!(
        rt.presented("send/amount").is_some(),
        "the amount field stays editable"
    );
}

#[test]
fn a_cap_limits_the_amount_and_the_max_button() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    state.selected = Some(0);
    state.wallets[0].balances[Asset::Usdt.index()] = 100_000_000;
    state.wallets[0].balances[Asset::Pol.index()] = 1_000_000_000_000_000_000;
    state.send_settings.limits[Asset::Usdt.index()] = TextEdit::new("10");
    state.open_send();
    state.send.to = TextEdit::new(State::TEST_RECIPIENT);
    assert_eq!(state.send.asset, Asset::Usdt);

    state.send.amount = TextEdit::new("11");
    assert_eq!(
        state.send_problem(),
        Some("send.err_limit"),
        "a typed amount above the cap is refused"
    );
    state.send.amount = TextEdit::new("10");
    assert_eq!(state.send_problem(), None);

    state.send.amount = TextEdit::new("");
    state.set_max_amount();
    assert_eq!(
        state.send.amount.text, "10",
        "Max fills the cap instead of the whole balance"
    );
}

#[test]
fn a_cap_keeps_its_value_across_a_language_change() {
    let _locale = i18n::test_guard();
    i18n::set_locale(0);
    let mut state = State::with_fixtures();
    state.send_settings.limits[Asset::Usdt.index()] = TextEdit::new("2.5");

    let ru = i18n::index_of("ru").expect("ru catalog");
    state.set_locale(ru);
    assert_eq!(state.send_settings.limits[Asset::Usdt.index()].text, "2,5");
    assert_eq!(state.send_asset_limit(Asset::Usdt), Some(2_500_000));

    state.set_locale(0);
    assert_eq!(state.send_settings.limits[Asset::Usdt.index()].text, "2.5");
    assert_eq!(state.send_asset_limit(Asset::Usdt), Some(2_500_000));
}

#[test]
fn typing_a_cap_saves_it_once_after_the_debounce() {
    let _locale = i18n::test_guard();
    i18n::set_locale(0);
    let vault = crate::keystore::memory();
    let cloud = crate::remote::memory();
    crate::keys::bind(&*vault, &*cloud, TEST_APP_PASSWORD).unwrap();

    let mut state = State::with_fixtures();
    state.vault = Some(vault.clone());
    state.remote = Some(cloud.clone());
    state.open_send_settings();
    let mut rt = rt(state);

    type_into(&mut rt, "send-settings/limit/USDT", "3");
    assert_eq!(rt.state.send_settings.limits[Asset::Usdt.index()].text, "3");
    // The field is saved locally at once, but the cloud write waits for the debounce.
    assert!(cloud.send_settings().unwrap().is_none());
    advance(&mut rt, 1.2);
    wait_settings(&mut rt);
    assert_eq!(rt.state.settings_error, None);

    let master = crate::keys::master(&*vault, &*cloud).unwrap();
    let saved = crate::keys::load_send_settings(&*cloud, &master)
        .unwrap()
        .expect("the debounced write landed");
    assert_eq!(saved.limits[Asset::Usdt.index()], "3000000");
}

#[test]
fn the_transfer_settings_save_to_the_cloud_and_load_at_launch() {
    let _locale = i18n::test_guard();
    i18n::set_locale(0);
    let vault = crate::keystore::memory();
    let cloud = crate::remote::memory();
    crate::keys::bind(&*vault, &*cloud, TEST_APP_PASSWORD).unwrap();

    let mut first = State::with_fixtures();
    first.vault = Some(vault.clone());
    first.remote = Some(cloud.clone());
    first.send_settings.order = [Asset::Pol, Asset::Usdc, Asset::Usdt];
    first.send_settings.limits[Asset::Usdc.index()] = TextEdit::new("2.5");
    first.send_settings.show_max = false;
    // The real controls call this from their own handlers; the test writes the fields
    // directly, so it marks the record changed the same way a cap keystroke would.
    first.send_limit_typed(0.0);
    first.commit_send_settings();

    let mut first_rt = rt(first);
    wait_settings(&mut first_rt);
    assert!(
        first_rt.state.settings_idle(),
        "the save and its read-back finish"
    );
    assert_eq!(first_rt.state.settings_error, None);

    let master = crate::keys::master(&*vault, &*cloud).unwrap();
    let saved = crate::keys::load_send_settings(&*cloud, &master)
        .unwrap()
        .expect("one sealed settings row");
    assert_eq!(saved.order_assets(), [Asset::Pol, Asset::Usdc, Asset::Usdt]);
    assert_eq!(saved.limits[Asset::Usdc.index()], "2500000");
    assert!(!saved.show_max);

    // A second device starts from the local defaults and takes the cloud row at launch.
    let mut second = State::with_fixtures();
    second.vault = Some(vault);
    second.remote = Some(cloud);
    assert_eq!(
        second.send_asset_order(),
        [Asset::Usdt, Asset::Usdc, Asset::Pol]
    );
    second.refresh_send_settings();
    let mut second_rt = rt(second);
    wait_settings(&mut second_rt);
    assert_eq!(second_rt.state.settings_error, None);
    assert_eq!(
        second_rt.state.send_asset_order(),
        [Asset::Pol, Asset::Usdc, Asset::Usdt]
    );
    assert_eq!(
        second_rt.state.send_settings.limits[Asset::Usdc.index()].text,
        "2.5"
    );
    assert!(!second_rt.state.send_settings.show_max);
}
