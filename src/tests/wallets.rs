use super::*;
use super::testkit::*;

#[test]
fn removing_a_wallet_leaves_the_others() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    bind_password(&mut rt.state);
    scene_home(&mut rt.state);
    settle(&mut rt);
    rt.state.open_remove();
    rt.state.wallet_detail.remove_password = TextEdit::new(TEST_APP_PASSWORD);
    let before = rt.state.wallets.len();
    rt.state.remove_wallet(0.0);
    settle(&mut rt);
    assert_eq!(rt.state.wallets.len(), before - 1);
    assert_eq!(rt.state.screen, Screen::List);
    assert!(rt.state.selected.is_none());
    assert!(rt.presented("toast").is_some());
}

/// Deleting a cloud row asks for the password that opens the wallet keys. An empty field
/// presses nothing, a wrong password keeps the sheet open with an error, and only the right
/// one removes the wallet.
#[test]
fn removing_a_wallet_needs_the_wallet_password() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    bind_password(&mut rt.state);
    scene_home(&mut rt.state);
    settle(&mut rt);
    rt.state.open_remove();
    settle(&mut rt);
    assert!(
        rt.presented("home/remove-password").is_some(),
        "the confirmation holds the password field"
    );
    let before = rt.state.wallets.len();

    tap(&mut rt, "home/remove-confirm");
    assert_eq!(rt.state.wallets.len(), before, "an empty field deletes nothing");
    assert!(rt.state.wallet_detail.removing, "the sheet stays open");

    type_into(&mut rt, "home/remove-password", "not the password");
    tap(&mut rt, "home/remove-confirm");
    assert_eq!(rt.state.wallets.len(), before, "a wrong password deletes nothing");
    assert_eq!(
        rt.state.wallet_detail.remove_error,
        Some("lock.wrong_password")
    );
    assert!(rt.state.wallet_detail.removing, "the sheet stays open");
    assert!(
        rt.state.wallet_detail.remove_password.text.is_empty(),
        "the rejected password is cleared"
    );

    type_into(&mut rt, "home/remove-password", TEST_APP_PASSWORD);
    tap(&mut rt, "home/remove-confirm");
    assert_eq!(rt.state.wallets.len(), before - 1);
    assert_eq!(rt.state.screen, Screen::List);
    assert!(
        rt.state.wallet_detail.remove_password.text.is_empty(),
        "the password does not outlive the sheet"
    );
}

#[test]
fn the_remove_confirmation_is_a_sheet_and_nothing_is_deleted_before_it() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_home(&mut rt.state);
    settle(&mut rt);
    // The danger zone sits below the fold, so the button is reached through state here.
    assert!(
        rt.find("home/remove").is_some(),
        "the remove button is mounted"
    );
    rt.state.open_remove();
    settle(&mut rt);
    assert!(rt.presented("sheet").is_some(), "the sheet is on screen");
    let ([x, y, w, h], _) = rt.presented("sheet/panel").expect("the dialog panel");
    assert!((w - model::PHONE_W * 0.9).abs() < 0.5, "panel width {w}");
    assert!(
        (x - (model::PHONE_W - w) / 2.0).abs() < 0.5,
        "panel is horizontally centred, x {x}"
    );
    assert!(
        (y + h / 2.0 - model::PHONE_H / 2.0).abs() < 0.5,
        "panel is vertically centred, y {y}, h {h}"
    );
    let before = rt.state.wallets.len();

    tap(&mut rt, "home/remove-cancel");
    assert!(!rt.state.wallet_detail.removing);
    assert_eq!(rt.state.wallets.len(), before, "cancelling deletes nothing");
    // Exiting elements keep a keyed rect for the length of their transition; the opacity is
    // what says whether it is still on screen.
    advance(&mut rt, 0.4);
    let opacity = rt.presented("sheet").map_or(0.0, |(_, opacity)| opacity);
    assert!(opacity < 0.05, "the sheet is fading out, opacity {opacity}");
}

/// Return in the password field is the same action as the confirm button, after the same
/// non-empty guard, so the modal's one form submits from the keyboard.
#[test]
fn return_in_the_remove_password_removes_the_wallet() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    bind_password(&mut rt.state);
    scene_home(&mut rt.state);
    settle(&mut rt);
    rt.state.open_remove();
    settle(&mut rt);
    let before = rt.state.wallets.len();
    type_into(&mut rt, "home/remove-password", TEST_APP_PASSWORD);
    rt.key(rune::KeyEvent {
        key: rune::Key::Enter,
        mods: Default::default(),
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert_eq!(rt.state.wallets.len(), before - 1);
    assert_eq!(rt.state.screen, Screen::List);
}

/// The confirmation is a real modal, not a painted panel over a still-live page: it names
/// itself as a dialog, prunes the page behind it from the accessibility tree, and Escape is the
/// same way out as Cancel.
#[test]
fn the_remove_confirmation_is_a_modal_dialog() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_home(&mut rt.state);
    settle(&mut rt);
    rt.state.open_remove();
    settle(&mut rt);

    let panel = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("sheet/panel"))
        .expect("the sheet panel");
    assert_eq!(panel.role, "dialog", "the panel announces itself as a dialog");
    assert!(panel.label.is_some(), "the dialog carries the confirmation text");
    assert!(
        !a11y_has(&rt, "home/remove"),
        "the page behind an open modal leaves the accessibility tree"
    );

    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert!(
        !rt.state.wallet_detail.removing,
        "Escape dismisses the confirmation"
    );
}

/// A confirm button that cannot be taken must say so, not only look faint: `focusable(false)`
/// alone takes it out of the tab order while a reader still announces an available button. The
/// sheet opens with an empty field, so this is the control a reader meets in that state.
#[test]
fn the_remove_confirmation_reports_its_disabled_button() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    bind_password(&mut rt.state);
    scene_home(&mut rt.state);
    settle(&mut rt);
    rt.state.open_remove();
    settle(&mut rt);
    assert!(
        a11y_states(&rt, "home/remove-confirm").contains(&"disabled".to_string()),
        "an empty field leaves the confirm button disabled"
    );

    type_into(&mut rt, "home/remove-password", TEST_APP_PASSWORD);
    settle(&mut rt);
    assert!(
        !a11y_states(&rt, "home/remove-confirm").contains(&"disabled".to_string()),
        "a password makes the button available"
    );
}

