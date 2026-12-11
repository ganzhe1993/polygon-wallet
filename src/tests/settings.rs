use super::*;
use super::testkit::*;

#[test]
fn the_language_picker_is_a_three_column_grid() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    rt.state.set_locale(0);
    scene_settings_app(&mut rt.state);
    settle(&mut rt);
    let count = crate::i18n::NATIVE_NAMES.len();
    assert_eq!(count, 9, "nine catalogs fill three rows of three");
    let rects: Vec<[f32; 4]> = (0..count)
        .map(|index| {
            rt.presented(&format!("as/lang/{index}"))
                .unwrap_or_else(|| panic!("no cell for language {index}"))
                .0
        })
        .collect();
    for (index, rect) in rects.iter().enumerate() {
        assert!(
            rect[0] >= 0.0 && rect[0] + rect[2] <= model::PHONE_W + 0.5,
            "cell {index} fits: {rect:?}"
        );
        assert!(
            rect[1] >= 0.0 && rect[1] + rect[3] <= model::PHONE_H + 0.5,
            "cell {index} fits: {rect:?}"
        );
    }
    for row in rects.chunks(3) {
        assert!(
            row.iter().all(|rect| (rect[1] - row[0][1]).abs() < 0.5),
            "three cells share one row: {row:?}"
        );
        assert!(
            row.iter().all(|rect| (rect[2] - row[0][2]).abs() < 0.5),
            "cells in one row are equal width: {row:?}"
        );
        assert!(
            row.windows(2)
                .all(|pair| pair[0][0] + pair[0][2] < pair[1][0]),
            "cells in one row do not overlap: {row:?}"
        );
    }
    for line in 1..3 {
        let above = &rects[(line - 1) * 3];
        assert!(
            rects[line * 3][1] > above[1] + above[3],
            "row {line} sits below row {}: {rects:?}",
            line - 1
        );
    }
    tap(&mut rt, "as/lang/2");
    assert_eq!(rt.state.locale, 2);
    assert_eq!(crate::i18n::LOCALES[2].0, "zh-TW");
    rt.state.set_locale(0);
}

#[test]
fn switching_language_redraws_the_same_screen() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_home(&mut rt.state);
    rt.frame(0.0);
    rt.state.set_locale(i18n::index_of("zh-CN").unwrap());
    settle(&mut rt);
    assert_eq!(rt.state.screen, Screen::Home);
    let labels: Vec<String> = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.label.filter(|l| l == "转账"))
        .collect();
    assert!(!labels.is_empty(), "the send action is labelled 转账");
    rt.state.set_locale(0);
}

#[test]
fn the_settings_block_moves_the_bottom_bar() {
    let _locale = i18n::test_guard();
    use crate::app::LayoutField;
    let mut rt = rt(State::with_fixtures());
    scene_settings_app(&mut rt.state);
    settle(&mut rt);

    // The bottom-bar block lives in app settings; the top navigation is gone entirely.
    assert!(rt.find("subnav").is_none(), "顶部导航已删除");
    assert_eq!(crate::theme::metrics::MENU_H, 70.0, "底部栏默认高度为 70px");
    assert_eq!(rt.state.layout.bottom_h, crate::theme::metrics::MENU_H);
    assert_eq!(rt.state.layout.bottom_offset, 0.0);
    // Only a phone draws the interface block; the desktop window's frame fixes the bar.
    for field in [LayoutField::BottomHeight, LayoutField::BottomOffset] {
        let key = format!("{}/slider", field.key());
        assert_eq!(
            rt.find(&key).is_some(),
            crate::ui::PHONE,
            "the {field:?} slider is drawn on a phone only"
        );
    }

    // The minus and plus buttons step the value and stay inside the slider's range.
    if crate::ui::PHONE {
        tap(&mut rt, "ui/bottom-h/minus");
        assert_eq!(
            rt.state.layout.bottom_h,
            crate::theme::metrics::MENU_H - 1.0
        );
        tap(&mut rt, "ui/bottom-h/plus");
        assert_eq!(rt.state.layout.bottom_h, crate::theme::metrics::MENU_H);
    }

    // A layout change reaches the bar the next frame; an out-of-range offset is clamped.
    rt.state.set_layout(LayoutField::BottomHeight, 90.0);
    rt.state.set_layout(LayoutField::BottomOffset, 999.0);
    settle(&mut rt);
    assert_eq!(rt.state.layout.bottom_offset, 16.0);
    assert_eq!(rt.presented("menu").expect("menu").0[3], 90.0);

    // The buttons fill the bar height at that offset too.
    let bar = rt.presented("menu").expect("menu").0;
    for key in ["menu/wallet", "menu/settings"] {
        let button = rt.presented(key).expect(key).0;
        assert!(
            (button[3] - bar[3]).abs() < 0.5,
            "{key} does not fill the bar height: {button:?} vs {bar:?}"
        );
        assert!(
            button[1] >= bar[1] - 0.5,
            "{key} starts above the bar: {button:?} vs {bar:?}"
        );
    }
}

#[test]
fn stored_settings_apply_at_launch_and_are_clamped() {
    let _locale = i18n::test_guard();
    use crate::app::LayoutField;
    let mut state = State::with_fixtures();
    state.apply_prefs(&crate::prefs::Prefs {
        locale: "ru".into(),
        appearance: 2,
        bottom_h: 999.0,
        bottom_offset: -999.0,
        cf_account: "account".into(),
        cf_database: "database".into(),
        ..crate::prefs::Prefs::default()
    });
    assert_eq!(state.locale, i18n::index_of("ru").expect("ru catalog"));
    assert_eq!(state.appearance, model::Appearance::Dark);
    assert_eq!(
        state.layout.bottom_h,
        *LayoutField::BottomHeight.range().end()
    );
    assert_eq!(
        state.layout.bottom_offset,
        *LayoutField::BottomOffset.range().start()
    );
    // A hand-edited value outside the three choices is the system default, not a panic.
    state.apply_prefs(&crate::prefs::Prefs {
        appearance: 9,
        ..crate::prefs::Prefs::default()
    });
    assert_eq!(state.appearance, model::Appearance::System);
    state.set_locale(0);
}

#[test]
fn settings_keep_language_interface_and_about_only() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    tap(&mut rt, "menu/settings");
    settle(&mut rt);
    assert_eq!(rt.state.screen, Screen::AppSettings);
    assert!(rt.find("as/api-token").is_none(), "no old R2 token field");
    assert!(rt.find("as/bucket").is_none(), "no bucket field");
    assert!(rt.find("as/cloud").is_some(), "the cloud block is here");
    assert!(
        rt.find("as/cloud-retry").is_none(),
        "reconnecting lives on the list banner, not in settings"
    );
    assert!(
        rt.find("as/reveal-password").is_none(),
        "the saved password is never shown from settings"
    );
    assert!(rt.find("as/hide-password").is_none());
    assert!(rt.find("as/password-card").is_none());
    assert!(rt.find("as/about").is_some());
    assert!(rt.find("as/guide").is_some(), "About opens the wallet guide");
    assert!(rt.find("as/lang/0").is_some());
    assert_eq!(
        rt.find("ui/bottom-h/slider").is_some(),
        crate::ui::PHONE,
        "the interface block is a phone setting"
    );
    assert!(rt.find("as/appearance").is_some(), "the theme block is here");
}

#[test]
fn the_appearance_block_pins_a_palette_or_follows_the_host() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_settings_app(&mut rt.state);
    settle(&mut rt);
    // The runtime's host is dark, and following it is the default.
    assert_eq!(rt.state.appearance, model::Appearance::System);
    assert!(rt.state.appearance.dark(true));
    assert!(!rt.state.appearance.dark(false));

    let rects: Vec<[f32; 4]> = (0..3)
        .map(|index| {
            rt.presented(&format!("segment{index}"))
                .unwrap_or_else(|| panic!("no appearance segment {index}"))
                .0
        })
        .collect();
    assert!(
        rects
            .windows(2)
            .all(|pair| pair[0][0] + pair[0][2] <= pair[1][0] + 0.5),
        "the three choices sit side by side: {rects:?}"
    );
    assert!(
        rects.iter().all(|rect| rect[1] + rect[3] <= model::PHONE_H),
        "the block is laid out on screen: {rects:?}"
    );

    tap(&mut rt, "segment1");
    assert_eq!(
        rt.state.appearance,
        model::Appearance::Light,
        "the light segment pins a light palette"
    );
    assert!(
        !rt.state.appearance.dark(true),
        "an explicit choice beats a dark host"
    );
    tap(&mut rt, "segment2");
    assert_eq!(rt.state.appearance, model::Appearance::Dark);
    assert!(
        rt.state.appearance.dark(false),
        "dark stays dark on a light host"
    );
    tap(&mut rt, "segment0");
    assert_eq!(rt.state.appearance, model::Appearance::System);
}

#[test]
fn the_about_card_opens_the_wallet_guide() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    tap(&mut rt, "menu/settings");
    settle(&mut rt);
    // Let the screen transition finish before input, so the wheel reaches the new body.
    advance(&mut rt, 0.5);
    // The About card is the last block; wheel it into the viewport before tapping.
    for _ in 0..20 {
        rt.wheel(195.0, 420.0, -400.0);
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    let (rect, _) = rt
        .presented("as/guide")
        .expect("the guide action is drawn");
    assert!(
        rect[1] + rect[3] <= model::PHONE_H,
        "the About action is on screen: {rect:?}"
    );

    tap(&mut rt, "as/guide");
    assert_eq!(rt.state.screen, Screen::Guide);
    assert!(rt.presented("guide/rules").is_some(), "the guide is drawn");
    assert!(
        rt.state.menu() == crate::app::Menu::Settings,
        "the guide belongs to the Settings tab"
    );

    tap(&mut rt, "header/back");
    assert_eq!(rt.state.screen, Screen::AppSettings);
}

#[test]
fn a_rightward_swipe_is_the_back_button_on_the_settings_subpages() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());

    scene_guide(&mut rt.state);
    settle(&mut rt);
    assert_eq!(rt.state.screen, Screen::Guide);
    swipe(&mut rt, (24.0, 80.0), (200.0, 84.0));
    assert_eq!(
        rt.state.screen,
        Screen::AppSettings,
        "指南页鼠标右拖回到设置"
    );

    scene_password_change(&mut rt.state);
    settle(&mut rt);
    assert_eq!(rt.state.screen, Screen::Password);
    swipe_touch(&mut rt, (24.0, 80.0), (200.0, 84.0));
    assert_eq!(
        rt.state.screen,
        Screen::AppSettings,
        "修改密码页手指右滑回到设置"
    );
}
