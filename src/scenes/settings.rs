use super::*;
use crate::app::*;
use crate::i18n;
use rune::TextEdit;
use zeroize::Zeroizing;

pub(crate) fn scene_settings_app(s: &mut State) {
    s.is_scene = true;
    s.lock.stage = LockStage::Unlocked;
    s.ready = true;
    s.cf_account = "023e105f4ecef8ad9ca31a8372d0c353".into();
    s.cf_database = "8d2f7e2a-0000-4000-8000-000000000000".into();
    s.open_app_settings();
}

/// The appearance block's light choice: an explicit palette must redraw the whole window even
/// when the host reports dark, so the snapshot proves the override reaches every screen layer.
pub(crate) fn scene_settings_light(s: &mut State) {
    scene_settings_app(s);
    s.appearance = model::Appearance::Light;
}

pub(crate) fn scene_guide(s: &mut State) {
    scene_settings_app(s);
    s.open_guide();
}

pub(crate) fn scene_guide_ru(s: &mut State) {
    let locale = i18n::index_of("ru").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_guide(s);
}

pub(crate) fn scene_guide_hi(s: &mut State) {
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_guide(s);
}

pub(crate) fn scene_password_change(s: &mut State) {
    scene_wallets(s);
    s.open_password_change();
    // `open_password_change` generates a real value; the snapshot uses the fixed shape instead.
    s.password_form.current = TextEdit::new("correct horse battery");
    s.password_form.new = Zeroizing::new(SCENE_GENERATED_PASSWORD.into());
    s.password_form.confirm = TextEdit::new(SCENE_GENERATED_PASSWORD);
    s.password_form.saved = true;
}
