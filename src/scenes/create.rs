use super::*;
use crate::app::*;
use rune::TextEdit;

pub(crate) fn scene_create_name(s: &mut State) {
    s.is_scene = true;
    s.lock.stage = LockStage::Unlocked;
    s.ready = true;
    s.start_create();
    s.create.name = TextEdit::new("Wallet");
}

/// The key worker is running: the action reads "Working…" until the detail page opens.
pub(crate) fn scene_create_name_working(s: &mut State) {
    scene_create_name(s);
    s.create.working = true;
}
