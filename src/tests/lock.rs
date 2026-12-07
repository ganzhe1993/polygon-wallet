use super::testkit::*;
use super::*;

/// Android's prompt is asynchronous: the lock asks through the frame's `Tx`, and the answer
/// arrives as an action on a later frame.
#[test]
fn the_asynchronous_system_prompt_unlocks_the_wallet() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    state.lock.stage = LockStage::Checking;
    state.gate = std::sync::Arc::new(crate::gate::FakeGate::with_ui_presence());
    state.begin_unlock();
    let mut rt = rt(state);
    assert!(
        rt.user_presence().is_some(),
        "the lock asks the OS through the frame"
    );
    rt.resolve_user_presence(Ok(())).unwrap();
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert_eq!(rt.state.lock.stage, LockStage::Unlocked);
}

#[test]
fn a_cancelled_asynchronous_prompt_stays_on_the_lock() {
    let _locale = i18n::test_guard();
    let mut state = State::with_fixtures();
    state.lock.stage = LockStage::Checking;
    state.gate = std::sync::Arc::new(crate::gate::FakeGate::with_ui_presence());
    state.begin_unlock();
    let mut rt = rt(state);
    assert!(rt.user_presence().is_some());
    rt.resolve_user_presence(Err(rune::UserPresenceError::Cancelled))
        .unwrap();
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert_eq!(rt.state.lock.stage, LockStage::Denied);
    assert_eq!(rt.state.lock.error, Some("lock.denied"));
}
