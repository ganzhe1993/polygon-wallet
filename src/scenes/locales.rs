use super::*;
use crate::app::State;
use crate::i18n;

pub(crate) fn scene_locale_zh_cn(s: &mut State) {
    let locale = i18n::index_of("zh-CN").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_home(s);
}

pub(crate) fn scene_locale_ru(s: &mut State) {
    let locale = i18n::index_of("ru").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_send(s);
}

pub(crate) fn scene_locale_hi(s: &mut State) {
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_home(s);
}
