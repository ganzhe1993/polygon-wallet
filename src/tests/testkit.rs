use super::*;
use crate::remote::Remote as _;

pub(super) const TEST_APP_PASSWORD: &str = "correct horse battery";

/// Binds TEST_APP_PASSWORD to the state's existing doubles, without adding a wallet row.
pub(super) fn bind_password(state: &mut State) {
    let vault = state.vault.as_ref().expect("test vault");
    let cloud = state.remote.as_ref().expect("test cloud");
    crate::keys::bind(&**vault, &**cloud, TEST_APP_PASSWORD).unwrap();
}

/// Replaces the state's vault and cloud with fresh doubles, binds TEST_APP_PASSWORD to a new
/// master, and writes one sealed wallet row for `address`. The password a test used to type
/// now comes from the vault, so it is installed here once.
pub(super) fn install_key(state: &mut State, address: &str, key: [u8; 32]) {
    let vault = crate::keystore::memory();
    let cloud = crate::remote::memory();
    crate::keys::bind(&*vault, &*cloud, TEST_APP_PASSWORD).unwrap();
    let master = crate::keys::master(&*vault, &*cloud).unwrap();
    let record =
        crate::seal::seal_wallet(&master, address, crate::seal::SLOT_KEY, &key).unwrap();
    let profile = crate::seal::seal_wallet(
        &master,
        address,
        crate::seal::SLOT_PROFILE,
        br#"{"name":"Test","created_at":0,"balances":["0","0","0"],"transfers":[]}"#,
    )
    .unwrap();
    cloud.put_wallet(address, Some(&record), &profile).unwrap();
    state.vault = Some(vault);
    state.remote = Some(cloud);
}

/// Steps frames until the send worker leaves the signing stage and any receipt check it
/// started has answered (Argon2id is slow in a debug build, so a fixed number of frames is
/// not enough).
pub(super) fn wait_send(rt: &mut Runtime<State>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while std::time::Instant::now() < deadline {
        if rt.state.send.stage != SendStage::Signing && !rt.state.send_checking() {
            break;
        }
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
}

/// Steps frames until the create worker lands the wallet and opens its detail page.
pub(super) fn wait_create(rt: &mut Runtime<State>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rt.state.create.working && std::time::Instant::now() < deadline {
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
}

pub(super) fn rt(state: State) -> Runtime<State> {
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, view::view, (model::PHONE_W, model::PHONE_H), env);
    // The headless runtime does not know about `AppSpec::poll`; attach it so timers and the
    // signing sequence run exactly as they do in the window.
    rt.poll = Some(poll);
    rt.frame(0.0);
    rt.settle_all();
    rt
}

/// Redraws after a direct `rt.state` change: the runtime only repaints when it is told to.
pub(super) fn settle(rt: &mut Runtime<State>) {
    rt.invalidate();
    rt.frame(0.0);
    rt.settle_all();
}

/// Runs the clock forward, for transitions that are timed rather than sprung.
pub(super) fn advance(rt: &mut Runtime<State>, seconds: f64) {
    let steps = (seconds * 60.0).round() as usize;
    for _ in 0..steps {
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
}

/// Focuses the field named `key` and types `text` into it. `paste` queues the edit, so the
/// text only reaches the `TextEdit` on the next frame.
pub(super) fn type_into(rt: &mut Runtime<State>, key: &str, text: &str) {
    tap(rt, key);
    rt.paste(text);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

/// Presses and releases at `key`'s centre. Motion is settled first, so the layout position
/// `find` returns is also where the element is drawn and picked.
pub(super) fn tap(rt: &mut Runtime<State>, key: &str) {
    rt.settle_all();
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

/// Drags the primary pointer (mouse or finger) between two phone points, in steps so the
/// runtime sees travel rather than a teleport.
pub(super) fn swipe(rt: &mut Runtime<State>, from: (f32, f32), to: (f32, f32)) {
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    rt.pointer_move((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(to.0, to.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(to.0, to.1);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

/// The same gesture with a finger, which meets touch slop instead of pointer capture.
pub(super) fn swipe_touch(rt: &mut Runtime<State>, from: (f32, f32), to: (f32, f32)) {
    rt.touch(1, rune::TouchPhase::Started, from.0, from.1, 0.0);
    rt.touch(
        1,
        rune::TouchPhase::Moved,
        (from.0 + to.0) / 2.0,
        (from.1 + to.1) / 2.0,
        0.01,
    );
    rt.frame(1.0 / 60.0);
    rt.touch(1, rune::TouchPhase::Moved, to.0, to.1, 0.02);
    rt.frame(1.0 / 60.0);
    rt.touch(1, rune::TouchPhase::Ended, to.0, to.1, 0.03);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

/// A crisp QR PNG for the image path, built from the same encoder the receive screen uses.
pub(super) fn qr_png(text: &str) -> Vec<u8> {
    use qrcodegen::{QrCode, QrCodeEcc};

    let code = QrCode::encode_text(text, QrCodeEcc::Low).expect("small test payload");
    let modules = code.size() as u32;
    let scale = 8u32;
    let margin = 4u32;
    let side = (modules + margin * 2) * scale;
    let mut rgba = vec![255u8; (side * side * 4) as usize];
    for y in 0..modules {
        for x in 0..modules {
            if !code.get_module(x as i32, y as i32) {
                continue;
            }
            let px0 = (x + margin) * scale;
            let py0 = (y + margin) * scale;
            for py in py0..py0 + scale {
                for px in px0..px0 + scale {
                    let at = ((py * side + px) * 4) as usize;
                    rgba[at..at + 3].fill(0);
                }
            }
        }
    }
    let image = image::RgbaImage::from_raw(side, side, rgba).unwrap();
    let mut png = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    png
}

/// A review-stage send with an installed key and a funded chain double, so the only thing
/// left to decide is the system gate.
pub(super) fn funded_review(key_byte: u8) -> State {
    let mut state = State::with_fixtures();
    state.open_wallet(0);
    let address = state.wallet().unwrap().address.clone();
    install_key(&mut state, &address, {
        let mut key = [0u8; 32];
        key[31] = key_byte;
        key
    });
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
    state
}

/// A review-stage token send whose POL balance covers the estimated gas but not the fixed
/// fallback, so the test proves which number the worker reserved.
pub(super) fn tight_gas_send(gas_estimate: Option<u64>, estimate_fails: bool) -> State {
    let mut state = State::with_fixtures();
    let address = state.wallets[0].address.clone();
    install_key(&mut state, &address, {
        let mut key = [0u8; 32];
        key[31] = 9;
        key
    });
    state.chain = std::sync::Arc::new(crate::chain::FakeChain {
        snapshot: crate::chain::Snapshot {
            // 0.003 POL: enough for the 30,000 estimate, not for the 65,000 fallback.
            balances: [3_000_000_000_000_000, 0, 1_000_000],
            nonce: 0,
            fees: crate::chain::Fees {
                base_fee: 30_000_000_000,
                priority_fee: 30_000_000_000,
                gas_price: 30_000_000_000,
            },
        },
        gas_estimate,
        estimate_fails,
        ..Default::default()
    });
    state.open_wallet(0);
    state.open_send();
    state.send.asset = Asset::Usdc;
    state.send.to = TextEdit::new(State::TEST_RECIPIENT);
    state.send.amount = TextEdit::new("1");
    state.send.stage = SendStage::Review;
    state
}

/// Steps frames until the backup flow reaches `stage`. The system gate and the key worker
/// both run off-thread, so a fixed number of frames is not enough.
pub(super) fn wait_backup(rt: &mut Runtime<State>, stage: BackupStage) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rt.state.backup.stage != stage && std::time::Instant::now() < deadline {
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
}

/// Steps frames until the backup flow's system check has answered, granted or not.
pub(super) fn wait_backup_gate(rt: &mut Runtime<State>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rt.state.backup.pending.is_some() && std::time::Instant::now() < deadline {
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
}

/// The accessibility states of the node keyed `key`, as `Runtime::accessibility_json` reports
/// them (a node with no states gets an empty list). `states` carries strings such as `disabled`,
/// `checked` and `focused`, which is how a control says more than its label.
pub(super) fn a11y_states<S: 'static>(rt: &Runtime<S>, key: &str) -> Vec<String> {
    fn walk(node: &serde_json::Value, key: &str, out: &mut Vec<String>) {
        if node.get("key").and_then(|k| k.as_str()) == Some(key)
            && let Some(states) = node.get("states").and_then(|s| s.as_array())
        {
            out.extend(states.iter().filter_map(|s| s.as_str()).map(str::to_owned));
        }
        if let Some(children) = node.get("children").and_then(|c| c.as_array()) {
            for child in children {
                walk(child, key, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(&rt.accessibility_json(), key, &mut out);
    out
}

/// Whether the accessibility tree exposes a node keyed `key` at all. An `a11y_hidden` node
/// is omitted together with its subtree, so this is the check for "a reader can reach it".
pub(super) fn a11y_has<S: 'static>(rt: &Runtime<S>, key: &str) -> bool {
    fn walk(node: &serde_json::Value, key: &str) -> bool {
        if node.get("key").and_then(|k| k.as_str()) == Some(key) {
            return true;
        }
        node.get("children")
            .and_then(|c| c.as_array())
            .is_some_and(|children| children.iter().any(|child| walk(child, key)))
    }
    walk(&rt.accessibility_json(), key)
}

pub(super) fn backup_state(key: [u8; 32]) -> State {
    let mut state = State::with_fixtures();
    let address = crate::evm::address_from_key(&key).expect("a valid key");
    install_key(&mut state, &address, key);
    state.wallets[0].address = address;
    state.selected = Some(0);
    state.screen = Screen::Home;
    state.open_backup();
    state
}
