use super::{
    TryRecvError, Duration, TextEdit, Zeroizing, keys, model, SignPhase, Screen, State,
    SendStage, SetupEvent, SetupPassword, SetupStep,
};

/// Keys returned as data rather than written with the `t!` macro are invisible to the
/// translation-key test, which only reads literals; this proves each one resolves in the
/// active catalog.
#[test]
fn every_dynamic_key_resolves() {
    let _guard = crate::i18n::test_guard();
    for key in [
        "create.name_required",
        "create.vault_failed",
        "create.vault_unavailable",
        "send.err_address",
        "send.err_amount",
        "send.err_fee",
        "send.err_self",
        "send.err_password_title",
        "send.err_password_body",
        "send.err_locked_title",
        "send.err_locked_body",
        "password.short",
        "password.mismatch",
        "password.wrong",
        "password.failed",
        "password.not_set",
        "password.old_required",
        "lock.password_empty",
        "lock.wrong_password",
        "setup.err_ack",
        "setup.err_credentials",
        "toast.password_changed",
        "toast.remove_failed",
        "toast.save_failed",
        "toast.cloud_failed",
        "cloud.err_account",
        "cloud.err_auth",
        "cloud.err_conflict",
        "cloud.err_missing",
        "cloud.err_network",

        "cloud.err_vault",
        "cloud.err_no_master",
        "cloud.err_wrong_password",
        "cloud.not_configured",
        "list.cloud_failed",
        "list.loading",
    ] {
        assert_ne!(crate::i18n::t(key), key, "`{key}` is not in en.json");
    }
}

#[test]
fn a_token_that_cannot_name_an_account_opens_the_fallback_field() {
    let mut state = unlocked_state();
    state.setup.step = SetupStep::Cloud;
    assert!(
        !state.setup.show_account,
        "the first attempt asks for the token only"
    );

    state.apply_setup_event(SetupEvent::Failed("cloud.err_account"));
    assert!(
        state.setup.show_account,
        "the account id field is the fallback, not a guess"
    );
    assert_eq!(state.setup.error, Some("cloud.err_account"));
    assert_eq!(state.setup.step, SetupStep::Cloud, "still on the cloud step");
}

#[test]
fn a_password_change_needs_the_current_password_typed_first() {
    let mut state = unlocked_state();
    state.open_password_change();
    state.password_form.confirm = TextEdit::new(state.password_form.new.to_string());
    state.password_form.saved = true;

    state.password_begin();
    assert_eq!(state.password_form.error, Some("password.old_required"));
    assert!(
        state.password_task.is_none(),
        "nothing is sent without the current password"
    );
}

#[test]
fn a_password_change_uses_the_generated_value_and_its_acknowledgement() {
    let mut state = unlocked_state();
    state.open_password_change();
    let generated = state.password_form.new.to_string();
    assert!(
        generated.chars().filter(|c| *c != '-').count() >= 32,
        "the change form starts from a generated password"
    );

    state.password_form.current = TextEdit::new("correct horse battery");
    state.password_form.confirm = TextEdit::new("not the generated one");
    state.password_form.saved = true;
    state.password_begin();
    assert_eq!(state.password_form.error, Some("password.mismatch"));
    assert!(state.password_task.is_none());

    state.password_form.confirm = TextEdit::new(generated);
    state.password_form.saved = false;
    state.password_begin();
    assert_eq!(state.password_form.error, Some("setup.err_ack"));
    assert!(state.password_task.is_none(), "saving it comes first");
}

#[test]
fn a_rejected_generated_password_switches_to_the_existing_database_mode() {
    let mut state = unlocked_state();
    state.setup.step = SetupStep::Cloud;
    state.setup.mode = SetupPassword::Generated;
    state.setup.password =
        Zeroizing::new("K7QF-9XMR-2BVN-4WPD-8HJT-3CLS-6YRA-5GZE".into());

    state.apply_setup_event(SetupEvent::Failed("cloud.err_wrong_password"));
    assert_eq!(state.setup.mode, SetupPassword::Existing);
    assert_eq!(state.setup.step, SetupStep::Password);
    assert!(
        state.setup.password.is_empty(),
        "the generated candidate is dropped, never shown as if it opened this database"
    );
    assert_eq!(state.setup.error, Some("setup.err_existing"));

    state.set_setup_mode(0);
    assert_eq!(state.setup.mode, SetupPassword::Generated);
    assert!(
        !state.setup.password.is_empty(),
        "switching back generates a fresh candidate"
    );
}

/// Both test doubles, with the app password bound to a fresh master, so an operation that
/// needs the vault has one.
fn unlocked_state() -> State {
    let state = State::with_fixtures();
    let vault = state.vault.clone().expect("test vault");
    let cloud = state.remote.clone().expect("test cloud");
    keys::bind(&*vault, &*cloud, "correct horse battery").expect("a fresh master");
    state
}

#[test]
fn a_created_wallet_gets_a_real_address_from_the_cloud() {
    let mut state = unlocked_state();
    state.start_create();
    state.create.name = TextEdit::new("Ops");
    state.create_wallet();
    assert!(state.create.working, "the form reports the worker");

    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while state.create.working && std::time::Instant::now() < deadline {
        let Some(receiver) = state.create_task.take() else {
            break;
        };
        match receiver.try_recv() {
            Ok(event) => {
                state.apply_create_event(event);
                break;
            }
            Err(TryRecvError::Empty) => {
                state.create_task = Some(receiver);
                std::thread::yield_now();
            }
            Err(TryRecvError::Disconnected) => break,
        }
    }
    assert_eq!(state.screen, Screen::Home, "the new wallet opens on its detail page");

    let wallet = &state.wallets[0];
    assert_eq!(wallet.name, "Ops");
    assert!(model::is_address(&wallet.address));
    assert!(wallet.balances.iter().all(|b| *b == 0));
    assert!(wallet.transfers.is_empty());

    let vault = state.vault.as_ref().unwrap();
    let cloud = state.remote.as_ref().unwrap();
    let master =
        keys::master(&**vault, &**cloud).expect("the app password opened the master");
    assert!(
        keys::wallet_key(&**cloud, &master, &wallet.address).is_ok(),
        "the cloud row holds a sealed key for the address it returned"
    );
    assert_eq!(cloud.wallets().unwrap().len(), 1, "one row per wallet");
}

#[test]
fn a_send_without_a_key_in_the_vault_stops_before_broadcast() {
    let mut state = State::with_fixtures();
    state.open_wallet(0);
    state.open_send();
    state.send.to = TextEdit::new(State::TEST_RECIPIENT);
    state.send.amount = TextEdit::new("1");
    state.review_send();
    state.confirm_send(0.0);
    assert_eq!(state.send.stage, SendStage::Signing);
    assert_eq!(state.send.phase, SignPhase::Authorizing);
}
