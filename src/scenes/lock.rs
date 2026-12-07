use super::*;
use crate::app::*;
use rune::TextEdit;

pub(crate) fn scene_lock_checking(s: &mut State) {
    s.is_scene = true;
    s.ready = false;
    s.lock.stage = LockStage::Checking;
}

pub(crate) fn scene_lock_setup(s: &mut State) {
    s.is_scene = true;
    s.ready = false;
    s.lock.stage = LockStage::NeedsSetup;
    s.lock.has_password = true;
}

pub(crate) fn scene_lock_denied(s: &mut State) {
    s.is_scene = true;
    s.ready = false;
    s.lock.stage = LockStage::Denied;
    s.lock.error = Some("lock.denied");
}

pub(crate) fn scene_lock_password(s: &mut State) {
    s.is_scene = true;
    s.ready = false;
    s.lock.stage = LockStage::Unsupported;
    s.lock.has_password = true;
    s.lock.password = TextEdit::new("correct horse battery");
}
