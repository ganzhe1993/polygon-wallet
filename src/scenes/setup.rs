use super::*;
use crate::app::*;
use crate::i18n;
use rune::TextEdit;
use zeroize::Zeroizing;

pub(crate) fn scene_setup_password(s: &mut State) {
    s.is_scene = true;
    s.lock.stage = LockStage::Unlocked;
    s.ready = false;
    s.screen = Screen::Setup;
    s.setup.mode = crate::app::SetupPassword::Generated;
    s.setup.step = crate::app::SetupStep::Password;
    s.setup.password = Zeroizing::new(SCENE_GENERATED_PASSWORD.into());
    s.setup.confirm = TextEdit::new("");
    s.setup.saved = false;
}

pub(crate) fn scene_setup_existing(s: &mut State) {
    scene_setup_password(s);
    s.setup.mode = crate::app::SetupPassword::Existing;
    s.setup.password = Zeroizing::new(String::new());
    s.setup.existing = TextEdit::new("correct horse battery");
}

pub(crate) fn scene_setup_cloud(s: &mut State) {
    scene_setup_password(s);
    s.setup.step = crate::app::SetupStep::Cloud;
    s.setup.saved = true;
    s.setup.confirm = TextEdit::new(SCENE_GENERATED_PASSWORD);
    s.setup.token = TextEdit::new("cf-token-placeholder");
}

/// A setup that stopped after the password reached the vault: only the token is left, and the
/// password step is not drawn at all.
pub(crate) fn scene_setup_resume(s: &mut State) {
    scene_setup_cloud(s);
    s.setup.mode = crate::app::SetupPassword::Saved;
    s.setup.resumed = true;
    s.setup.token = TextEdit::new("");
}

/// The fallback: the token could not name an account, so the id field is open.
pub(crate) fn scene_setup_cloud_account(s: &mut State) {
    scene_setup_cloud(s);
    s.setup.show_account = true;
    s.setup.account = TextEdit::new("023e105f4ecef8ad9ca31a8372d0c353");
    s.setup.error = Some("cloud.err_account");
}

pub(crate) fn scene_setup_ru(s: &mut State) {
    let locale = i18n::index_of("ru").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_setup_password(s);
}

pub(crate) fn scene_setup_hi(s: &mut State) {
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_setup_cloud(s);
}

pub(crate) fn scene_setup_hi_password(s: &mut State) {
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_setup_password(s);
}
