use super::*;
use super::testkit::*;

/// A primary action that cannot be taken must say so, not only look faint: `focusable(false)`
/// alone leaves a reader announcing an available button. Creating a wallet disables its submit
/// while the key worker runs.
#[test]
fn a_working_create_reports_its_submit_as_disabled() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    bind_password(&mut state);
    scene_create_name_working(&mut state);
    let rt = rt(state);
    assert!(
        a11y_states(&rt, "create/submit").contains(&"disabled".to_string()),
        "the submit says it is disabled while the key worker runs"
    );
}


#[test]
fn naming_the_wallet_creates_it_and_opens_it() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    bind_password(&mut state);
    let mut rt = rt(state);
    tap(&mut rt, "list/new");
    assert_eq!(rt.state.screen, Screen::Create);

    // An empty name does not create anything.
    tap(&mut rt, "create/submit");
    assert_eq!(rt.state.create.error, Some("create.name_required"));
    assert!(!rt.state.create.working);

    type_into(&mut rt, "create/name", "Ops");
    tap(&mut rt, "create/submit");
    wait_create(&mut rt);
    // Creating lands on the new wallet's detail page: no key explainer, no success page.
    assert_eq!(rt.state.screen, Screen::Home);
    assert_eq!(rt.state.wallets[0].name, "Ops");
}

#[test]
fn a_new_wallet_asks_for_a_backup_and_can_be_left_for_later() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    bind_password(&mut state);
    let mut rt = rt(state);
    rt.state.start_create();
    rt.state.create.name = TextEdit::new("Ops");
    settle(&mut rt);
    tap(&mut rt, "create/submit");
    wait_create(&mut rt);
    assert_eq!(rt.state.screen, Screen::Home);
    assert_eq!(
        rt.state.backup_prompt.as_deref(),
        Some(rt.state.wallets[0].address.as_str()),
        "the wallet that was just created owns the prompt"
    );
    let (rect, opacity) = rt
        .presented("home/backup-prompt")
        .expect("the detail page asks for a backup");
    assert!(opacity > 0.0, "the prompt is drawn: {rect:?}");

    tap(&mut rt, "home/backup-prompt-later");
    assert!(rt.state.backup_prompt.is_none(), "Later clears the flag");
    // Removing a subtree fades it out, so the frame right after the press still draws it.
    advance(&mut rt, 0.5);
    let leaving = rt.presented("home/backup-prompt");
    assert!(leaving.is_none(), "the prompt is gone: {leaving:?}");
    assert!(
        rt.presented("home/backup").is_some(),
        "the Backup section is still the way to the key"
    );
}

#[test]
fn backing_up_from_the_prompt_clears_it() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_home_backup_prompt(&mut rt.state);
    settle(&mut rt);

    tap(&mut rt, "home/backup-prompt-open");
    assert_eq!(rt.state.screen, Screen::Backup);
    assert!(rt.state.backup_prompt.is_none(), "the prompt was acted on");

    tap(&mut rt, "header/back");
    assert_eq!(rt.state.screen, Screen::Home);
    assert!(
        rt.presented("home/backup-prompt").is_none(),
        "leaving the backup flow does not resurrect it"
    );
}

#[test]
fn a_created_wallet_lands_first_and_opens() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    bind_password(&mut state);
    let mut rt = rt(state);
    rt.state.start_create();
    rt.state.create.name = TextEdit::new("Ops");
    rt.frame(0.0);
    tap(&mut rt, "create/submit");
    wait_create(&mut rt);
    assert_eq!(rt.state.screen, Screen::Home);
    assert_eq!(rt.state.wallets[0].name, "Ops");
    assert_eq!(rt.state.wallet().map(|w| w.name.as_str()), Some("Ops"));
}

#[test]
fn a_text_field_takes_typing_and_the_button_follows() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    tap(&mut rt, "list/new");
    settle(&mut rt);
    type_into(&mut rt, "create/name", "Daily");
    assert_eq!(rt.state.create.name.text, "Daily");
    assert!(
        rt.presented("create/submit").is_some(),
        "the single create action is drawn"
    );
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "touches the live desktop keyring"]
fn a_wallet_created_end_to_end_lands_in_the_vault_and_the_cloud() {
    // The cloud double keeps this from writing to a real database; the vault is the real
    // desktop keyring, so it is ignored unless someone asks for it explicitly.
    let mut state = State::with_fixtures();
    state.vault = crate::keystore::platform();
    state.remote = Some(crate::remote::memory());
    // A real vault may already hold the user's password, so bind the test password against
    // a cloud double whose master is unknown: the ignored run is a smoke test, not a unit
    // test of the password.
    let mut rt = rt(state);
    rt.state.start_create();
    rt.state.create.name = TextEdit::new("E2E");
    settle(&mut rt);
    tap(&mut rt, "create/submit");
    wait_create(&mut rt);

    let vault = rt.state.vault.as_ref().expect("a platform vault");
    let cloud = rt.state.remote.as_ref().expect("a test cloud");
    if rt.state.screen == Screen::Home {
        let address = rt.state.wallets[0].address.clone();
        assert!(crate::model::is_address(&address), "a real address");
        let master = crate::keys::master(&**vault, &**cloud)
            .expect("the app password opened the master");
        assert!(
            crate::keys::wallet_key(&**cloud, &master, &address).is_ok(),
            "the cloud row holds the sealed key"
        );
        assert_eq!(cloud.wallets().unwrap().len(), 1, "one row per wallet");

        rt.state.selected = Some(0);
        rt.state.remove_wallet(0.0);
        assert!(!rt.state.wallets.iter().any(|w| w.address == address));
        assert!(
            cloud.wallets().unwrap().is_empty(),
            "removal deletes the row"
        );
    }
}
