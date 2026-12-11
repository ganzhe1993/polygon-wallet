use super::*;
use super::testkit::*;

#[test]
fn every_wallet_card_stays_within_the_phone() {
    let _locale = i18n::test_guard();
    let rt = rt(State::with_fixtures());
    assert_eq!(
        rt.state.wallets.len(),
        1,
        "the fixture is one neutral account"
    );
    for (index, wallet) in rt.state.wallets.iter().enumerate() {
        let rect = rt
            .presented(&format!("wallet/{}", wallet.address))
            .expect("a wallet card")
            .0;
        assert!(rect[2] > 200.0, "card {} is {} wide", index, rect[2]);
        assert!(rect[0] >= 0.0 && rect[0] + rect[2] <= model::PHONE_W + 0.5);
    }
    assert!(
        rt.presented("badge/testnet").is_none(),
        "no testnet badge in a mainnet-only build"
    );
    assert!(
        rt.presented("list/restore").is_none(),
        "there is no backup package to restore"
    );
}

#[test]
fn the_desktop_titlebar_sits_above_the_fixed_phone_frame() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    let band = theme::metrics::TITLEBAR_H;
    rt.set_viewport((model::PHONE_W, model::PHONE_H + band), 2.0);
    settle(&mut rt);

    // The opening content fit runs before the native window reports chrome insets. The
    // window height alone must already reserve the band, or the fit adds it below the
    // centred phone and the bottom menu can leave the screen.
    let bar = rt
        .presented("window/titlebar")
        .expect("the titlebar band before insets")
        .0;
    assert_eq!(bar[3], band, "the band is one titlebar tall");
    assert_eq!(bar[1], 0.0, "the band starts at the window top: {bar:?}");
    let phone = rt.presented("phone").expect("the phone frame").0;
    assert_eq!(phone[1], band, "the phone starts below the band: {phone:?}");
    assert_eq!(phone[3], model::PHONE_H, "the phone keeps its fixed height");

    // Once the controls report their insets the layout is unchanged.
    let mut insets = rune::ChromeInsets::default();
    insets.height = band;
    rt.set_chrome_insets(insets);
    settle(&mut rt);
    assert_eq!(
        rt.presented("phone").expect("the phone frame").0,
        phone,
        "insets keep the frame"
    );

    assert!(rt.presented("window/minimize").is_some(), "minimize stays");
    assert!(rt.presented("window/close").is_some(), "close stays");
    assert!(
        rt.presented("window/maximize").is_none(),
        "a fixed phone has no maximize button"
    );
}

/// A page with no back chevron starts its title where the body starts: one spacing step in,
/// not one step plus an invisible chevron's worth. The padded spacer that used to stand in for
/// the chevron doubled the indent on the setup and lock headers.
#[test]
fn a_header_without_a_back_button_starts_its_title_one_step_in() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_setup_password(&mut rt.state);
    settle(&mut rt);

    let title = rt.presented("header/title").expect("the setup title").0;
    assert!(
        (title[0] - crate::theme::metrics::PAD).abs() < 0.5,
        "the title starts one spacing step in: {title:?}"
    );
    assert!(rt.presented("header/back").is_none(), "setup has no back");
}

/// A phone's column is the window in either orientation; a tablet gets the fixed 390-point
/// wallet column, centred, with only the height following the slab.
#[test]
fn a_phone_stretches_and_a_tablet_keeps_the_fixed_width_column() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());

    // Landscape phone: its short side keeps it a phone, so the column stretches.
    rt.set_viewport((844.0, 390.0), 2.0);
    settle(&mut rt);
    let phone = rt.presented("phone").expect("the wallet column").0;
    assert_eq!(phone, [0.0, 0.0, 844.0, 390.0], "a phone fills the window");

    // Portrait tablet: 390 points wide, centred, as tall as the window.
    rt.set_viewport((768.0, 1024.0), 2.0);
    settle(&mut rt);
    let phone = rt.presented("phone").expect("the wallet column").0;
    assert_eq!(
        phone[2],
        model::PHONE_W,
        "a tablet fixes the width: {phone:?}"
    );
    assert_eq!(
        phone[0],
        (768.0 - model::PHONE_W) / 2.0,
        "the column is centred: {phone:?}"
    );
    assert_eq!(phone[3], 1024.0, "the height follows the tablet: {phone:?}");

    // Safe-area insets are taken out before the height and the centring, and the keyboard is
    // a bottom inset like the navigation bar.
    rt.set_safe_area([24.0, 24.0, 20.0, 24.0]);
    rt.set_keyboard_inset(200.0);
    settle(&mut rt);
    let phone = rt.presented("phone").expect("the wallet column").0;
    assert_eq!(
        phone[1], 24.0,
        "the column starts below the status bar: {phone:?}"
    );
    assert_eq!(
        phone[3],
        1024.0 - 24.0 - 200.0,
        "the keyboard lifts the column: {phone:?}"
    );
    assert_eq!(
        phone[0],
        24.0 + (768.0 - 24.0 - 24.0 - model::PHONE_W) / 2.0,
        "the column is centred inside the safe area: {phone:?}"
    );
}

/// A tablet dialog dims the wallet column, not the empty margins beside it, and its panel
/// keeps the phone's 90%-width size instead of stretching to the slab.
#[test]
fn a_tablet_dialog_covers_the_column_not_the_slab() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_tx_detail(&mut rt.state);
    rt.set_viewport((768.0, 1024.0), 2.0);
    settle(&mut rt);

    let column = rt.presented("phone").expect("the wallet column").0;
    let scrim = rt.presented("tx-detail").expect("the detail scrim").0;
    assert_eq!(scrim, column, "the scrim covers the wallet column");

    let panel = rt.presented("tx-detail/panel").expect("the detail panel").0;
    assert!(
        (panel[2] - model::PHONE_W * 0.9).abs() < 0.5,
        "panel width {}",
        panel[2]
    );
    assert!(
        (panel[0] - (column[0] + (column[2] - panel[2]) / 2.0)).abs() < 0.5,
        "the panel is centred in the column: {panel:?}"
    );
}

#[test]
fn a_dialog_scrim_covers_the_desktop_titlebar() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_tx_detail(&mut rt.state);
    let band = theme::metrics::TITLEBAR_H;
    rt.set_viewport((model::PHONE_W, model::PHONE_H + band), 2.0);
    settle(&mut rt);

    // The scrim is a sibling of the band, not a child of the phone, so it dims the whole
    // window. Parenting it to the phone left the band bright and live above a modal.
    let scrim = rt.presented("tx-detail").expect("the detail scrim").0;
    assert_eq!(scrim[1], 0.0, "the scrim starts at the window top: {scrim:?}");
    assert_eq!(
        scrim[3],
        model::PHONE_H + band,
        "the scrim covers the band and the phone: {scrim:?}"
    );
    let panel = rt.presented("tx-detail/panel").expect("the detail panel").0;
    assert!(
        panel[1] >= band,
        "the dialog is centred below the band, not on it: {panel:?}"
    );
}
