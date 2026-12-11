use super::*;
use super::testkit::*;

#[test]
fn the_send_flow_needs_a_valid_address_and_a_balance() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_send(&mut rt.state);
    rt.state.send.to = TextEdit::new("0xnot-an-address");
    settle(&mut rt);
    assert_eq!(rt.state.send_problem(), Some("send.err_address"));
    let review = rt
        .presented("send/review")
        .expect("the review button is mounted");
    assert!(review.1 > 0.0);
    tap(&mut rt, "send/review");
    assert_eq!(rt.state.send.stage, SendStage::Compose);

    rt.state.wallet_mut().unwrap().balances =
        [100_000_000_000_000_000_000, 45_000_000_000, 21_300_500_000];
    rt.state.send.to = TextEdit::new(State::TEST_RECIPIENT);
    rt.state.send.amount = TextEdit::new("999999");
    settle(&mut rt);
    assert_eq!(rt.state.send_problem(), Some("send.err_amount"));

    rt.state.send.amount = TextEdit::new("1250.50");
    settle(&mut rt);
    assert_eq!(rt.state.send_problem(), None);
    tap(&mut rt, "send/review");
    assert_eq!(rt.state.send.stage, SendStage::Review);
}

/// A focused field owns Return, so the form wires it to the same check as Review. Pressing it
/// in the amount field moves to Review instead of doing nothing.
#[test]
fn return_in_the_send_form_reviews_the_transfer() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_send(&mut rt.state);
    rt.state.wallet_mut().unwrap().balances =
        [100_000_000_000_000_000_000, 45_000_000_000, 21_300_500_000];
    rt.state.send.amount = TextEdit::new("1");
    settle(&mut rt);
    tap(&mut rt, "send/amount");
    rt.key(rune::KeyEvent {
        key: rune::Key::Enter,
        mods: Default::default(),
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert_eq!(rt.state.send.stage, SendStage::Review);
}

#[test]
fn the_max_button_is_a_trailing_accessory_of_the_amount_field() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_send(&mut rt.state);
    rt.state.wallet_mut().unwrap().balances[Asset::Usdc.index()] = 100_000_000;
    rt.state.send.asset = Asset::Usdc;
    settle(&mut rt);

    let ([fx, fy, fw, fh], _) = rt.presented("send/amount").expect("金额输入框");
    let ([mx, my, mw, mh], _) = rt.presented("send/max").expect("最大按钮");
    // The max pill lives inside the amount box's right end, on the same row as the value.
    assert!(mx > fx + fw / 2.0, "最大按钮在金额输入框的右半边");
    assert!(mx + mw <= fx + fw, "最大按钮没有伸出输入框");
    assert!(my >= fy && my + mh <= fy + fh, "最大按钮与输入框同高");

    tap(&mut rt, "send/max");
    assert_eq!(rt.state.send.amount.text, "100");
}

#[test]
fn the_send_screen_opens_the_scanner_and_a_scanned_address_fills_the_recipient() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_send(&mut rt.state);
    settle(&mut rt);
    tap(&mut rt, "send/scan");
    assert_eq!(rt.state.screen, Screen::Scan);
    assert!(
        rt.presented("scan/from-image").is_some(),
        "the image path stays available even with no camera"
    );
    assert!(
        rt.presented("scan/preview").is_some(),
        "the scanner draws its preview panel"
    );

    // The headless state never permits capture, so it reports the no-camera reason
    // instead of opening a device.
    assert_eq!(
        rt.state.scan.phase.error_key(),
        Some("scan.no_camera"),
        "a scene or test must not reach a real camera"
    );

    rt.state.apply_scan_text(
        &format!("ethereum:{}@137", State::TEST_RECIPIENT),
        0.0,
    );
    settle(&mut rt);
    assert_eq!(rt.state.screen, Screen::Send);
    assert_eq!(rt.state.send.to.text, State::TEST_RECIPIENT);
    assert_eq!(rt.state.send.stage, SendStage::Compose);

    // A payload that is not an address stays on the scanner and changes nothing.
    rt.state.open_send();
    rt.state.open_scan();
    rt.state.apply_scan_text("hello", 0.0);
    assert_eq!(rt.state.screen, Screen::Scan);
    assert_eq!(rt.state.scan.phase.error_key(), Some("scan.err_address"));
}

#[test]
fn an_image_with_an_address_qr_fills_the_recipient() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    state.open_send();
    state.open_scan();
    let png = qr_png(&format!("ethereum:{}@137", State::TEST_RECIPIENT));
    state.request_scan_image(rune::FileHandle::from_bytes("address.png", png));
    let mut rt = rt(state);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rt.state.screen == Screen::Scan && std::time::Instant::now() < deadline {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.screen, Screen::Send);
    assert_eq!(rt.state.send.to.text, State::TEST_RECIPIENT);
}

#[test]
fn a_send_without_a_key_stops_before_broadcast() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    state.chain = std::sync::Arc::new(crate::chain::FakeChain {
        snapshot: crate::chain::Snapshot {
            balances: [1_000_000_000_000_000_000, 0, 2_000_000_000],
            ..Default::default()
        },
        ..Default::default()
    });
    let mut rt = rt(state);
    scene_send_review(&mut rt.state);
    rt.frame(0.0);
    tap(&mut rt, "send/sign");
    assert_eq!(rt.state.send.stage, SendStage::Signing);

    // The fixture has no app password (no master) in the test vault, so signing cannot
    // start and nothing is ever broadcast.
    wait_send(&mut rt);
    assert_eq!(
        rt.state.send.stage,
        SendStage::Failed(model::SendFailure::Locked)
    );
    assert!(
        rt.presented("send/sign").is_none(),
        "no button pretends the transfer is ready"
    );
}

#[test]
fn a_send_asks_the_system_gate_before_it_signs() {
    let _locale = i18n::test_guard();
    let mut state = funded_review(13);
    state.gate = std::sync::Arc::new(crate::gate::FakeGate::new(
        crate::gate::GateStatus::Ready,
        false,
    ));
    let mut rt = rt(state);
    rt.state.confirm_send(0.0);
    assert_eq!(rt.state.send.stage, SendStage::Signing);
    assert_eq!(
        rt.state.send.phase,
        SignPhase::Authorizing,
        "the first step is the system prompt, not signing"
    );
    wait_send(&mut rt);
    assert_eq!(
        rt.state.send.stage,
        SendStage::Failed(model::SendFailure::Auth)
    );
    assert!(rt.state.send.hash.is_empty(), "nothing was broadcast");
    assert!(
        rt.state.wallet().unwrap().transfers.is_empty(),
        "a refused unlock leaves no activity"
    );
    settle(&mut rt);
    assert!(
        rt.presented("send/retry").is_some(),
        "the refusal is a retryable failure, not a stuck screen"
    );
}

#[test]
fn an_asynchronous_system_prompt_authorizes_the_send() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    state.open_wallet(0);
    let address = state.wallet().unwrap().address.clone();
    install_key(&mut state, &address, {
        let mut key = [0u8; 32];
        key[31] = 9;
        key
    });
    state.chain = std::sync::Arc::new(crate::chain::FakeChain {
        snapshot: crate::chain::Snapshot {
            balances: [1_000_000_000_000_000_000, 0, 2_000_000_000],
            nonce: 0,
            fees: crate::chain::Fees {
                base_fee: 30_000_000_000,
                priority_fee: 30_000_000_000,
                gas_price: 30_000_000_000,
            },
        },
        ..Default::default()
    });
    state.gate = std::sync::Arc::new(crate::gate::FakeGate::with_ui_presence());
    scene_send_review(&mut state);
    let mut rt = rt(state);
    tap(&mut rt, "send/sign");
    assert_eq!(rt.state.send.stage, SendStage::Signing);
    assert_eq!(rt.state.send.phase, SignPhase::Authorizing);
    assert!(
        rt.user_presence().is_some(),
        "the send asks the OS before it opens the key"
    );
    rt.resolve_user_presence(Ok(())).unwrap();
    wait_send(&mut rt);
    assert_eq!(rt.state.send.stage, SendStage::Sent);
    assert!(rt.state.send.hash.starts_with("0x"));
}

#[test]
fn a_target_without_a_system_gate_still_signs() {
    let _locale = i18n::test_guard();
    let mut state = funded_review(17);
    // `grant: false` proves the fallback never calls `unlock`: the launch password already
    // gated this target, and a send must not fail for a prompt it cannot show.
    state.gate = std::sync::Arc::new(crate::gate::FakeGate::new(
        crate::gate::GateStatus::Unsupported,
        false,
    ));
    let mut rt = rt(state);
    tap(&mut rt, "send/sign");
    wait_send(&mut rt);
    assert_eq!(rt.state.send.stage, SendStage::Sent);
    assert!(!rt.state.send.hash.is_empty());
}

#[test]
fn the_review_shows_the_recipient_in_full_and_names_the_sender() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    scene_send_review(&mut state);
    let name = state.wallet().unwrap().name.clone();
    let rt = rt(state);
    let elements = rt.elements();
    let texts: Vec<&str> = elements
        .iter()
        .filter_map(|element| element.text.as_deref())
        .collect();
    assert!(
        texts.contains(&State::TEST_RECIPIENT),
        "the recipient is shown whole: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| *text == name),
        "the sender is the wallet's name, not its address: {texts:?}"
    );
    assert!(
        !texts
            .iter()
            .any(|text| *text == model::short_address(State::TEST_RECIPIENT)),
        "no shortened recipient on the review page"
    );
    assert!(
        !texts.contains(&State::TEST_WALLET_ADDRESS),
        "the app's own address is not repeated on the review page"
    );
}

#[test]
fn a_signed_send_reaches_sent_with_a_fake_chain() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    state.open_wallet(0);
    let address = state.wallet().unwrap().address.clone();
    install_key(&mut state, &address, {
        let mut key = [0u8; 32];
        key[31] = 7;
        key
    });
    // A funded test double: the fixture wallet itself stays at zero.
    state.chain = std::sync::Arc::new(crate::chain::FakeChain {
        snapshot: crate::chain::Snapshot {
            balances: [1_000_000_000_000_000_000, 0, 2_000_000_000],
            nonce: 3,
            fees: crate::chain::Fees {
                base_fee: 30_000_000_000,
                priority_fee: 30_000_000_000,
                gas_price: 30_000_000_000,
            },
        },
        ..Default::default()
    });
    scene_send_review(&mut state);
    let mut rt = rt(state);
    tap(&mut rt, "send/sign");
    assert_eq!(rt.state.send.stage, SendStage::Signing);
    wait_send(&mut rt);
    assert_eq!(rt.state.send.stage, SendStage::Sent);
    assert!(rt.state.send.hash.starts_with("0x"));
    assert_eq!(rt.state.send.confirmed, Some(true));
    assert!(rt.presented("send/explorer").is_some());
    assert!(
        rt.state
            .wallet()
            .unwrap()
            .transfers
            .iter()
            .any(|transfer| transfer.hash == rt.state.send.hash),
        "a confirmed transfer stays in the local preview"
    );
}

#[test]
fn the_send_form_shows_its_error_only_after_review_is_pressed() {
    let _locale = i18n::test_guard();
    let mut rt = rt(State::with_fixtures());
    scene_send(&mut rt.state);
    assert_eq!(
        rt.state.send_hint(),
        None,
        "the empty compose form stays quiet"
    );

    rt.state.send.to = TextEdit::new("0xnot-an-address");
    settle(&mut rt);
    assert_eq!(
        rt.state.send_hint(),
        None,
        "typing does not turn the form red"
    );
    assert_eq!(rt.state.send_problem(), Some("send.err_address"));

    tap(&mut rt, "send/review");
    assert_eq!(
        rt.state.send.stage,
        SendStage::Compose,
        "an invalid address is blocked at Review"
    );
    assert_eq!(
        rt.state.send_hint(),
        Some("send.err_address"),
        "the press is what puts the message on screen"
    );

    rt.state.send.to = TextEdit::new(State::TEST_RECIPIENT);
    settle(&mut rt);
    assert_eq!(
        rt.state.send_hint(),
        Some("send.err_amount"),
        "once shown, the message follows the fields"
    );
}

#[test]
fn a_reverted_transfer_is_not_kept_as_activity() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    let address = state.wallets[0].address.clone();
    install_key(&mut state, &address, {
        let mut key = [0u8; 32];
        key[31] = 11;
        key
    });
    state.chain = std::sync::Arc::new(crate::chain::FakeChain {
        snapshot: crate::chain::Snapshot {
            // 2 POL, so 1 POL plus the fee fits and the revert is not a balance failure.
            balances: [2_000_000_000_000_000_000, 0, 0],
            nonce: 0,
            fees: crate::chain::Fees {
                base_fee: 30_000_000_000,
                priority_fee: 30_000_000_000,
                gas_price: 30_000_000_000,
            },
        },
        receipt: Some(false),
        ..Default::default()
    });
    state.open_wallet(0);
    state.open_send();
    // The fixture funds POL, not the asset the picker opens on.
    state.send.asset = Asset::Pol;
    state.send.to = TextEdit::new(State::TEST_RECIPIENT);
    state.send.amount = TextEdit::new("1");
    state.send.stage = SendStage::Review;
    let mut rt = rt(state);
    tap(&mut rt, "send/sign");
    wait_send(&mut rt);
    assert_eq!(
        rt.state.send.stage,
        SendStage::Failed(model::SendFailure::Reverted)
    );
    assert!(
        rt.state.wallet().unwrap().transfers.is_empty(),
        "a reverted transfer moved no funds and must not appear as activity"
    );
}

#[test]
fn a_sent_transfer_can_be_rechecked_for_its_receipt() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    state.selected = Some(0);
    state.screen = Screen::Send;
    state.send.stage = SendStage::Sent;
    state.send.hash =
        "0x2222222222222222222222222222222222222222222222222222222222222222".into();
    // The fake chain answers with a successful receipt; the bounded send worker has already
    // given up, so only the read-only recheck can land it.
    let mut rt = rt(state);
    settle(&mut rt);
    assert!(
        rt.presented("send/check").is_some(),
        "a pending send offers a recheck"
    );
    tap(&mut rt, "send/check");
    advance(&mut rt, 1.0);
    assert_eq!(rt.state.send.confirmed, Some(true));
    settle(&mut rt);
    assert!(
        rt.presented("send/check").is_none(),
        "a confirmed send hides the recheck"
    );
}

/// A locally recorded pending transfer is settled by the chain, not by the explorer: opening
/// its detail dialog asks for the receipt and updates both the stored row and the open dialog.
#[test]
fn opening_a_pending_transfer_checks_its_receipt() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    state.selected = Some(0);
    let hash = "0x4444444444444444444444444444444444444444444444444444444444444444";
    state.wallet_mut().unwrap().transfers.push(model::Transfer {
        hash: hash.into(),
        counterparty: State::TEST_RECIPIENT.into(),
        asset: Asset::Pol,
        amount: 1,
        at: model::now_ms(),
        incoming: false,
        confirmed: None,
    });
    let mut rt = rt(state);
    let transfer = rt.state.wallet().unwrap().transfers[0].clone();
    rt.state.open_tx_detail(transfer);
    settle(&mut rt);
    advance(&mut rt, 0.5);
    assert_eq!(
        rt.state.tx_detail.as_ref().map(|transfer| transfer.confirmed),
        Some(Some(true)),
        "the open dialog takes the chain's answer"
    );
    assert_eq!(
        rt.state.wallet().unwrap().transfers[0].confirmed,
        Some(true),
        "the stored row is settled too"
    );
}

/// The receipt is applied by hash even after the send form is gone, which is the state a
/// "Back home" or a relaunch leaves behind.
#[test]
fn a_receipt_marks_the_row_without_the_send_form() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    state.selected = Some(0);
    // The row is the only thing left of that send; no receipt write should be attempted.
    state.is_scene = true;
    let hash = "0x5555555555555555555555555555555555555555555555555555555555555555";
    state.wallet_mut().unwrap().transfers.push(model::Transfer {
        hash: hash.into(),
        counterparty: State::TEST_RECIPIENT.into(),
        asset: Asset::Pol,
        amount: 1,
        at: model::now_ms(),
        incoming: false,
        confirmed: None,
    });
    assert_eq!(state.send.stage, SendStage::Compose);
    assert!(state.apply_receipt(hash, true));
    assert_eq!(state.wallet().unwrap().transfers[0].confirmed, Some(true));
}

#[test]
fn a_send_reserves_the_chain_gas_estimate() {
    let _locale = i18n::test_guard();
    let mut rt = rt(tight_gas_send(Some(30_000), false));
    tap(&mut rt, "send/sign");
    wait_send(&mut rt);
    assert_eq!(rt.state.send.stage, SendStage::Sent);
    assert_eq!(rt.state.send.confirmed, Some(true));
}

#[test]
fn a_send_falls_back_when_the_gas_estimate_fails() {
    let _locale = i18n::test_guard();
    let mut rt = rt(tight_gas_send(None, true));
    tap(&mut rt, "send/sign");
    wait_send(&mut rt);
    assert_eq!(
        rt.state.send.stage,
        SendStage::Failed(model::SendFailure::Balance),
        "the 65,000 fallback no longer fits the POL balance"
    );
}
