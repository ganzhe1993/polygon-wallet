use super::*;
use super::testkit::*;

#[test]
fn the_password_screen_changes_the_app_password() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    let address = state.wallets[0].address.clone();
    install_key(&mut state, &address, [0x33u8; 32]);
    state.open_password_change();
    let mut rt = rt(state);
    let new_password = rt.state.password_form.new.to_string();
    assert!(
        new_password.chars().filter(|c| *c != '-').count() >= 32,
        "the change screen starts from a generated password"
    );
    rt.state.password_form.current = TextEdit::new(TEST_APP_PASSWORD);
    rt.state.password_form.confirm = TextEdit::new(new_password.clone());
    rt.state.password_form.saved = true;
    settle(&mut rt);
    assert!(
        rt.presented("password/current").is_some(),
        "the current password is asked for"
    );
    tap(&mut rt, "password/submit");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rt.state.password_form.working && std::time::Instant::now() < deadline {
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    assert_eq!(rt.state.screen, Screen::AppSettings);
    let vault = rt.state.vault.as_ref().expect("a test vault");
    let cloud = rt.state.remote.as_ref().expect("a test cloud");
    assert_eq!(
        &*crate::keys::saved_password(&**vault).unwrap(),
        new_password.as_str(),
        "the vault holds the generated new password"
    );
    assert!(
        crate::keys::master(&**vault, &**cloud).is_ok(),
        "the re-sealed master still opens"
    );
    assert!(
        crate::keys::wallet_key(&**cloud, &crate::keys::master(&**vault, &**cloud).unwrap(), &address).is_ok(),
        "the wallet row survived the password change"
    );
}
