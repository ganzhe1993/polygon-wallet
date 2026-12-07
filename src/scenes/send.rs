use super::*;
use crate::app::*;
use crate::model::*;
use rune::TextEdit;

pub(crate) fn scene_send(s: &mut State) {
    scene_home(s);
    s.open_send();
    s.send.asset = Asset::Usdc;
    s.send.to = TextEdit::new(SCENE_RECIPIENT);
}

/// The compose form after Review was pressed with a bad recipient: the fields stay as typed
/// and the message under them is the check's own.
pub(crate) fn scene_send_invalid(s: &mut State) {
    scene_send(s);
    s.send.to = TextEdit::new("0xnot-an-address");
    s.send.tried = true;
}

pub(crate) fn scene_send_review(s: &mut State) {
    scene_send(s);
    // 1 250.5 USDC in the active locale's separators, so the ru scene parses it too.
    s.send.amount = TextEdit::new(model::format_amount(1_250_500_000, 6, 2));
    s.send.stage = SendStage::Review;
}

/// The system prompt is up and the worker has not touched the key yet.
pub(crate) fn scene_send_auth(s: &mut State) {
    scene_send_review(s);
    s.send.stage = SendStage::Signing;
    s.send.phase = SignPhase::Authorizing;
}

pub(crate) fn scene_send_signing(s: &mut State) {
    scene_send_review(s);
    s.send.stage = SendStage::Signing;
    s.send.phase = SignPhase::Broadcast;
}

pub(crate) fn scene_send_sent(s: &mut State) {
    scene_send_review(s);
    s.send.stage = SendStage::Sent;
    s.send.hash = SCENE_TX_HASH.to_string();
    // A placeholder hash has no receipt; do not claim a confirmation the chain never sent.
    s.send.confirmed = None;
}

pub(crate) fn scene_send_error(s: &mut State) {
    scene_send_review(s);
    s.send.stage = SendStage::Failed(model::SendFailure::Broadcast);
    s.send.phase = SignPhase::Broadcast;
}

/// The scanner without a real device: the live app turns capture on in `on_ready`, which a
/// headless scene skips, so this shows the image path and the no-camera notice.
pub(crate) fn scene_scan(s: &mut State) {
    scene_send(s);
    s.open_scan();
}
