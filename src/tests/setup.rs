use super::*;
use super::testkit::*;

#[test]
fn a_rejected_token_reopens_the_cloud_step_instead_of_retrying_forever() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    let address = state.wallets[0].address.clone();
    install_key(&mut state, &address, [0x44u8; 32]);
    state.cloud_error = Some("cloud.err_auth");
    let mut rt = rt(state);
    settle(&mut rt);
    tap(&mut rt, "list/cloud-retry");
    assert_eq!(rt.state.screen, Screen::Setup);
    assert_eq!(rt.state.setup.step, SetupStep::Cloud);
    assert!(rt.presented("setup/token").is_some(), "a token can be entered");
    assert!(
        rt.presented("setup/account").is_some(),
        "a reconnect shows the stored account id, so a token from another account can be used"
    );
    assert_eq!(
        rt.state.setup.account.text, rt.state.cf_account,
        "the account id is carried over, not retyped"
    );
    assert_eq!(
        rt.state.setup.password.as_str(),
        TEST_APP_PASSWORD,
        "the vault password carries over, so the gate does not ask for it again"
    );
    assert_eq!(
        rt.state.setup.mode,
        crate::app::SetupPassword::Saved,
        "the carried password is never drawn again"
    );
    assert!(
        rt.presented("setup/back").is_none(),
        "a reconnect has no password step to go back to"
    );
}

#[test]
fn a_setup_that_stopped_after_the_password_resumes_at_the_token_step() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    // What a killed setup leaves behind: the password reached the vault, the token did not.
    let vault = crate::keystore::memory();
    crate::keys::save_password(&*vault, TEST_APP_PASSWORD).unwrap();
    state.vault = Some(vault);
    state.remote = None;
    state.ready = false;
    state.cf_account = String::new();
    state.cf_database = String::new();

    state.continue_to_setup();

    assert_eq!(state.screen, Screen::Setup);
    assert_eq!(state.setup.mode, crate::app::SetupPassword::Saved);
    assert_eq!(state.setup.step, SetupStep::Cloud);
    assert!(state.setup.resumed, "the screen says why it starts at the token");
    assert_eq!(
        state.setup.password.as_str(),
        TEST_APP_PASSWORD,
        "the stored password is reused, never replaced by a freshly generated one"
    );

    let mut rt = rt(state);
    settle(&mut rt);
    assert!(
        rt.presented("setup/token").is_some(),
        "the token is the only thing missing"
    );
    assert!(
        rt.presented("setup/password-confirm").is_none(),
        "the password ritual is not repeated"
    );
    assert!(
        rt.presented("setup/back").is_none(),
        "there is no password step behind a resume"
    );
}

#[test]
fn a_launch_that_lost_the_database_ids_keeps_the_password_it_has() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    let vault = crate::keystore::memory();
    crate::keys::save_password(&*vault, TEST_APP_PASSWORD).unwrap();
    let token = crate::pepper::seal(crate::keystore::TOKEN_ACCOUNT, b"cf-token").unwrap();
    crate::keystore::Vault::store(&*vault, crate::keystore::TOKEN_ACCOUNT, &token).unwrap();
    state.vault = Some(vault);
    state.remote = None;
    state.ready = false;
    // Preferences are gone, so neither id is known; the vault still holds both secrets.
    state.cf_account = String::new();
    state.cf_database = String::new();

    state.continue_to_setup();

    assert_eq!(state.screen, Screen::Setup);
    assert_eq!(
        state.setup.mode,
        crate::app::SetupPassword::Saved,
        "a known password is never replaced just because the ids were lost"
    );
    assert_eq!(state.setup.password.as_str(), TEST_APP_PASSWORD);
    assert_eq!(state.setup.step, SetupStep::Cloud);
}

#[test]
fn the_setup_gate_owns_a_device_without_both_secrets() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    state.ready = false;
    state.remote = None;
    // The state still says List; the gate must win, or a wallet list would be drawn before
    // there is any way to decrypt it.
    assert_eq!(state.screen, Screen::List);
    let rt = rt(state);
    assert!(rt.presented("setup/next").is_some(), "the gate is drawn");
    assert!(
        rt.presented("list/new").is_none(),
        "no wallet list behind the gate"
    );
    assert!(
        rt.presented("menu").is_none(),
        "the tabs would only lead back to the gate"
    );
}

#[test]
fn the_account_field_only_appears_when_the_token_cannot_name_one() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    state.ready = false;
    state.setup.step = SetupStep::Cloud;
    let mut rt = rt(state);
    settle(&mut rt);
    assert!(rt.presented("setup/token").is_some(), "the token is always asked");
    assert!(
        rt.presented("setup/account").is_none(),
        "the account id is not a second thing to type by default"
    );

    rt.state.setup.show_account = true;
    settle(&mut rt);
    assert!(
        rt.presented("setup/account").is_some(),
        "the fallback field is drawn when discovery failed"
    );
}

#[test]
fn the_setup_gate_requires_the_password_to_be_written_down() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    state.ready = false;
    state.screen = Screen::Setup;
    let mut rt = rt(state);
    rt.state.setup.password = Zeroizing::new(TEST_APP_PASSWORD.into());
    rt.state.setup.confirm = TextEdit::new(TEST_APP_PASSWORD);
    settle(&mut rt);
    assert!(
        rt.presented("setup/password/copy").is_some(),
        "the generated value can be copied without a password field"
    );
    assert!(
        rt.presented("setup/password-confirm").is_some(),
        "the value must be pasted back before the next step"
    );

    tap(&mut rt, "setup/next");
    assert_eq!(rt.state.setup.step, SetupStep::Password);
    assert_eq!(rt.state.setup.error, Some("setup.err_ack"));

    tap(&mut rt, "setup/saved");
    settle(&mut rt);
    tap(&mut rt, "setup/next");
    assert_eq!(
        rt.state.setup.step,
        SetupStep::Cloud,
        "the acknowledgement is the only way forward"
    );
    assert!(rt.presented("setup/connect").is_some());
}

#[test]
fn a_cloud_failure_offers_a_retry_instead_of_an_empty_list() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    rt.state.wallets.clear();
    rt.state.cloud_error = Some("cloud.err_network");
    settle(&mut rt);
    assert!(rt.presented("list/cloud").is_some(), "the banner is drawn");
    assert!(
        rt.presented("list/cloud-retry").is_some(),
        "the banner offers a retry"
    );
}

#[test]
fn the_keystore_is_the_only_key_store() {
    // Desktop targets use the operating system's vault. A target without one reports None,
    // and then the create flow refuses instead of writing a file.
    #[cfg(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "windows",
        target_os = "android",
        target_os = "ios"
    ))]
    assert!(
        crate::keystore::platform().is_some(),
        "every wired target has a platform vault"
    );
    #[cfg(not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "windows",
        target_os = "android",
        target_os = "ios"
    )))]
    assert!(crate::keystore::platform().is_none());

    // A wallet record is public data: address, name, balances and activity.
    let wallet = State::with_fixtures().wallets.remove(0);
    assert!(model::is_address(&wallet.address));
    assert!(!wallet.name.is_empty());
}

#[test]
fn a_launch_waits_for_the_system_gate() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    state.lock.stage = LockStage::Checking;
    state.ready = false;
    state.screen = Screen::List;
    state.gate = std::sync::Arc::new(crate::gate::FakeGate::new(
        crate::gate::GateStatus::Ready,
        false,
    ));
    state.begin_unlock();
    let mut rt = rt(state);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while rt.state.lock.stage == LockStage::Checking && std::time::Instant::now() < deadline {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.lock.stage, LockStage::Denied);
    assert!(
        rt.presented("lock/retry").is_some(),
        "a denied attempt stays on the lock screen"
    );

    rt.state.gate = std::sync::Arc::new(crate::gate::FakeGate::new(
        crate::gate::GateStatus::Ready,
        true,
    ));
    tap(&mut rt, "lock/retry");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while rt.state.lock.stage == LockStage::Checking && std::time::Instant::now() < deadline {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.lock.stage, LockStage::Unlocked);
    assert!(rt.find("screen/lock").is_none(), "the lock leaves the window");
}

#[test]
fn an_unsupported_gate_falls_back_to_the_app_password() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    let vault = state.vault.clone().unwrap();
    crate::keys::save_password(&*vault, "correct horse battery").unwrap();
    state.lock.stage = LockStage::Unsupported;
    state.lock.has_password = true;
    state.ready = false;
    state.screen = Screen::List;
    state.gate = std::sync::Arc::new(crate::gate::FakeGate::new(
        crate::gate::GateStatus::Unsupported,
        false,
    ));
    let mut rt = rt(state);
    assert!(rt.find("lock/password").is_some());

    type_into(&mut rt, "lock/password", "wrong password");
    tap(&mut rt, "lock/password-action");
    assert_eq!(rt.state.lock.stage, LockStage::Unsupported);
    assert_eq!(rt.state.lock.error, Some("lock.wrong_password"));

    type_into(&mut rt, "lock/password", "correct horse battery");
    tap(&mut rt, "lock/password-action");
    assert_eq!(rt.state.lock.stage, LockStage::Unlocked);
}
