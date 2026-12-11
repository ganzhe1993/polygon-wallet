use super::*;
use super::testkit::*;

#[test]
fn the_backup_warning_gates_both_methods() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_home(&mut rt.state);
    settle(&mut rt);
    // The backup row is the last card before the danger zone; bring it into the viewport
    // before pressing it, exactly as a person would.
    for _ in 0..12 {
        rt.wheel(model::PHONE_W / 2.0, 600.0, -200.0);
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    tap(&mut rt, "home/backup");
    assert_eq!(rt.state.screen, Screen::Backup);
    assert_eq!(rt.state.backup.stage, BackupStage::Warning);
    assert!(
        rt.presented("backup/method-qr").is_none(),
        "no method is reachable before the warning is acknowledged"
    );
    assert!(rt.presented("backup/acknowledge").is_some());

    tap(&mut rt, "backup/acknowledge");
    assert_eq!(rt.state.backup.stage, BackupStage::Options);
    assert!(rt.presented("backup/method-qr").is_some());
    assert!(rt.presented("backup/method-file").is_some());
}

#[test]
fn the_backup_qr_shows_the_vault_key_and_forgets_it_on_exit() {
    let _locale = i18n::test_guard();
    let key = [0x11u8; 32];
    let hex = crate::evm::hex_encode(&key);
    let mut state = backup_state(key);
    state.backup_proceed();
    let mut rt = rt(state);
    tap(&mut rt, "backup/method-qr");
    // The gate's answer opens the page and reads the key in the same step: no second button.
    wait_backup(&mut rt, BackupStage::Qr);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rt.state.backup.secret.is_none() && std::time::Instant::now() < deadline {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        rt.state.backup.secret.as_deref().map(String::as_str),
        Some(hex.as_str()),
        "the QR is built from the key the vault returned"
    );
    rt.settle_all();
    assert!(rt.presented("backup/qr").is_some(), "the QR is on screen");
    assert!(
        crate::ui::qr_cells(&hex).dark.len() > 100,
        "the key fills a scannable matrix"
    );
    // The page names the wallet the key belongs to and labels the address under the code, so
    // the `0x…` line is never read as the private key itself.
    let name = rt.state.wallet().map(|w| w.name.clone()).unwrap_or_default();
    let shown = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("backup/owner-name"))
        .and_then(|e| e.text.or(e.label));
    assert_eq!(shown.as_deref(), Some(name.as_str()));
    assert!(rt.presented("backup/address-label").is_some());
    assert!(rt.presented("backup/address").is_some());

    tap(&mut rt, "backup/qr-done");
    assert!(
        rt.state.backup.secret.is_none(),
        "leaving the QR drops the key from State"
    );
    assert_eq!(rt.state.backup.stage, BackupStage::Options);
}

#[test]
fn save_and_cancel_share_one_row_at_the_secondary_height() {
    let _locale = i18n::test_guard();
    let mut state = backup_state([0x88u8; 32]);
    state.backup_proceed();
    let mut rt = rt(state);
    tap(&mut rt, "backup/method-file");
    wait_backup(&mut rt, BackupStage::File);

    let save = rt.presented("backup/save").expect("the save button").0;
    let cancel = rt.presented("backup/cancel").expect("the cancel button").0;
    // A pair, not a stack: one row, one height, and that height is the secondary action's 46
    // points rather than the primary's 52.
    assert!(
        (save[1] - cancel[1]).abs() < 0.5,
        "save and cancel share a row: {save:?} vs {cancel:?}"
    );
    assert!(
        (save[3] - cancel[3]).abs() < 0.5,
        "save and cancel share a height: {save:?} vs {cancel:?}"
    );
    assert!(
        (cancel[3] - 46.0).abs() < 0.5,
        "the row is as tall as the secondary action: {cancel:?}"
    );
    // Cancel keeps the left half, and the two halves are equal.
    assert!(
        cancel[0] + cancel[2] <= save[0] + 0.5,
        "cancel sits left of save: {save:?} vs {cancel:?}"
    );
    assert!(
        (save[2] - cancel[2]).abs() < 0.5,
        "the halves are equal: {save:?} vs {cancel:?}"
    );
}

#[test]
fn the_test_build_has_no_backup_destination() {
    let _locale = i18n::test_guard();
    let mut state = backup_state([0x22u8; 32]);
    state.backup_proceed();
    let mut rt = rt(state);
    tap(&mut rt, "backup/method-file");
    wait_backup(&mut rt, BackupStage::File);
    // The test build has no destination on purpose: this proves a unit test can never
    // overwrite the developer's file.
    rt.state.backup_save();
    assert_eq!(rt.state.backup.error, Some("backup.no_folder"));
    assert!(rt.state.backup.saved_path.is_none());
}

#[test]
fn the_save_dialog_chooses_where_the_encrypted_file_goes() {
    let _locale = i18n::test_guard();
    let key = [0x44u8; 32];
    let address = crate::evm::address_from_key(&key).expect("a valid key");
    let mut state = backup_state(key);
    state.backup_proceed();
    let mut rt = rt(state);
    tap(&mut rt, "backup/method-file");
    wait_backup(&mut rt, BackupStage::File);
    tap(&mut rt, "backup/save");

    let (kind, options) = rt.file_dialog().expect("Save asks for a destination");
    assert_eq!(kind, rune::FileDialogKind::Save);
    let suggested = format!("polygon-wallet-{address}.json");
    assert_eq!(options.file_name.as_deref(), Some(suggested.as_str()));
    assert!(rt.state.backup.picking, "the form waits for the dialog");

    let dir = std::env::temp_dir().join(format!("polygon-wallet-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("chosen-name.json");
    rt.resolve_file_dialog(Some(path.clone()))
        .expect("the dialog answer");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rt.state.backup.saved_path.is_none() && std::time::Instant::now() < deadline {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        rt.state.backup.saved_path.as_deref(),
        Some(path.to_string_lossy().as_ref()),
        "the success card names the chosen path"
    );
    let blob = std::fs::read(&path).expect("the file is at the chosen path");
    let secret = crate::backup::decrypt(&blob, TEST_APP_PASSWORD)
        .expect("the app password opens the standard keystore");
    assert!(secret.address.eq_ignore_ascii_case(&address));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancelling_the_save_dialog_writes_nothing_and_keeps_the_form() {
    let _locale = i18n::test_guard();
    let mut state = backup_state([0x55u8; 32]);
    state.backup_proceed();
    let mut rt = rt(state);
    tap(&mut rt, "backup/method-file");
    wait_backup(&mut rt, BackupStage::File);
    tap(&mut rt, "backup/save");
    assert!(rt.file_dialog().is_some(), "a dialog is waiting");

    rt.resolve_file_dialog(None).expect("cancel the dialog");
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert!(!rt.state.backup.picking);
    assert!(rt.state.backup.saved_path.is_none());
    assert_eq!(rt.state.backup.error, None);
    assert!(rt.presented("backup/save").is_some());
}

#[test]
fn a_refused_system_unlock_keeps_both_backup_pages_shut() {
    let _locale = i18n::test_guard();
    let mut state = backup_state([0x33u8; 32]);
    state.backup_proceed();
    state.gate = std::sync::Arc::new(crate::gate::FakeGate::new(
        crate::gate::GateStatus::Ready,
        false,
    ));
    let mut rt = rt(state);

    tap(&mut rt, "backup/method-qr");
    wait_backup_gate(&mut rt);
    assert_eq!(
        rt.state.backup.stage,
        BackupStage::Options,
        "a cancelled unlock leaves the choice on screen"
    );
    assert_eq!(rt.state.backup.error, Some("backup.gate_denied"));
    assert!(rt.presented("backup/qr").is_none());

    tap(&mut rt, "backup/method-file");
    wait_backup_gate(&mut rt);
    assert_eq!(
        rt.state.backup.stage,
        BackupStage::Options,
        "the file form is behind the same check"
    );
    assert!(rt.presented("backup/save").is_none());
    assert!(rt.state.backup.secret.is_none());
}

#[test]
fn an_asynchronous_system_prompt_authorizes_the_backup() {
    let _locale = i18n::test_guard();
    let mut state = backup_state([0x66u8; 32]);
    state.backup_proceed();
    state.gate = std::sync::Arc::new(crate::gate::FakeGate::with_ui_presence());
    let mut rt = rt(state);

    tap(&mut rt, "backup/method-qr");
    assert_eq!(
        rt.state.backup.stage,
        BackupStage::Options,
        "the page waits for the activity's prompt"
    );
    assert!(
        rt.user_presence().is_some(),
        "the backup asks the OS before it opens the page"
    );
    rt.resolve_user_presence(Ok(())).unwrap();
    wait_backup(&mut rt, BackupStage::Qr);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rt.state.backup.secret.is_none() && std::time::Instant::now() < deadline {
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    assert!(
        rt.presented("backup/qr").is_some(),
        "the granted prompt shows the key without another step"
    );
}

#[test]
fn a_target_without_a_system_gate_still_opens_the_backup() {
    let _locale = i18n::test_guard();
    let mut state = backup_state([0x77u8; 32]);
    state.backup_proceed();
    // `grant: false` proves the fallback never calls `unlock`: the launch password already
    // gated this target, and a backup must not fail for a prompt it cannot show.
    state.gate = std::sync::Arc::new(crate::gate::FakeGate::new(
        crate::gate::GateStatus::Unsupported,
        false,
    ));
    let mut rt = rt(state);
    tap(&mut rt, "backup/method-file");
    wait_backup(&mut rt, BackupStage::File);
    assert!(rt.presented("backup/save").is_some());
}
