use super::{Appearance, Screen, State, Persist};
use crate::model::{Asset, format_amount, parse_amount};

/// 用户可调的底部导航栏布局。默认值等于当前 metrics，所以不动设置时界面与原来一致。
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct UiLayout {
    pub bottom_h: f32,
    pub bottom_offset: f32,
}

impl Default for UiLayout {
    fn default() -> Self {
        Self {
            bottom_h: crate::theme::metrics::MENU_H,
            bottom_offset: 0.0,
        }
    }
}

/// 两个可调项，供滑块的闭包按值捕获。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayoutField {
    BottomHeight,
    BottomOffset,
}

impl LayoutField {
    pub fn range(self) -> std::ops::RangeInclusive<f32> {
        match self {
            Self::BottomHeight => 62.0..=110.0,
            Self::BottomOffset => -16.0..=16.0,
        }
    }

    pub fn value(self, l: &UiLayout) -> f32 {
        match self {
            Self::BottomHeight => l.bottom_h,
            Self::BottomOffset => l.bottom_offset,
        }
    }

    /// The value inside this field's range; a corrupt preference cannot escape the slider.
    pub fn clamp(self, value: f32) -> f32 {
        let range = self.range();
        if value.is_finite() {
            value.clamp(*range.start(), *range.end())
        } else {
            *range.start()
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::BottomHeight => "ui.bottom_h",
            Self::BottomOffset => "ui.bottom_offset",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::BottomHeight => "ui/bottom-h",
            Self::BottomOffset => "ui/bottom-offset",
        }
    }
}

impl State {
    pub fn open_app_settings(&mut self) {
        self.scan.stop();
        self.forget_backup();
        self.language_open = false;
        self.list_edit = false;
        self.screen = Screen::AppSettings;
    }

    /// The wallet guide lives under About; it is read-only and has no keys or network work.
    pub fn open_guide(&mut self) {
        self.screen = Screen::Guide;
    }

    /// Sets the adjustable bottom-bar value, clamped to its slider's range. The caller decides
    /// when to persist: a slider drag calls this on every step and `persist_prefs` on release.
    pub fn set_layout(&mut self, field: LayoutField, value: f32) {
        let value = field.clamp(value);
        match field {
            LayoutField::BottomHeight => self.layout.bottom_h = value,
            LayoutField::BottomOffset => self.layout.bottom_offset = value,
        }
    }

    /// Remembers the current language and bar layout. Tiny and user-initiated, so it rides the
    /// same ordered writer as the public records instead of touching the disk in a frame.
    pub fn persist_prefs(&mut self) {
        if !self.live() {
            return;
        }
        let prefs = crate::prefs::Prefs {
            locale: crate::i18n::LOCALES[self.locale].0.to_string(),
            appearance: self.appearance.index() as u8,
            bottom_h: self.layout.bottom_h,
            bottom_offset: self.layout.bottom_offset,
            cf_account: self.cf_account.clone(),
            cf_database: self.cf_database.clone(),
            send: self.send_settings_data(),
        };
        if let Some(tx) = self.persist_channel() {
            let _ = tx.send(Persist::Prefs(prefs));
        }
    }

    /// Shows `key` for a couple of seconds. `poll` schedules the wake that clears it.
    pub fn show_toast(&mut self, key: &'static str, clock: f64) {
        self.toast = Some(key);
        self.toast_until = clock + 2.6;
        // `tick` speaks it; a repeated toast is a new message and must be said again.
        self.toast_announced = false;
    }

    pub fn set_locale(&mut self, index: usize) {
        // A cap field is display text in the current locale's separators, while the saved value
        // is base units. Read it before the switch and redraw it afterwards, so changing the
        // language never turns a valid cap into unparsable text. Invalid text is left as typed.
        let old_text: [String; 3] =
            std::array::from_fn(|i| self.send_settings.limits[i].text.clone());
        let caps: [Option<u128>; 3] = std::array::from_fn(|i| {
            Asset::from_index(i)
                .and_then(|asset| parse_amount(&old_text[i], asset.decimals()))
        });
        self.locale = index.min(crate::i18n::NATIVE_NAMES.len() - 1);
        crate::i18n::set_locale(self.locale);
        for asset in Asset::ALL {
            let text = match caps[asset.index()] {
                Some(raw) => format_amount(
                    raw,
                    asset.decimals(),
                    asset.decimals() as usize,
                ),
                None => old_text[asset.index()].clone(),
            };
            self.send_settings.limits[asset.index()] = rune::TextEdit::new(text);
        }
        self.persist_prefs();
    }

    /// Pins the palette, or hands it back to the host. The settings screen passes the segment
    /// index, which is also the stored preference value.
    pub fn set_appearance(&mut self, index: usize) {
        self.appearance = Appearance::from_index(index);
        self.persist_prefs();
    }

}

impl State {
    /// Applies the stored language and bar layout at launch. An empty or unknown language tag
    /// falls back to the system locale; the values are clamped so a hand-edited file cannot
    /// push the bottom menu off the wallet column.
    pub(crate) fn apply_prefs(&mut self, prefs: &crate::prefs::Prefs) {
        let locale =
            crate::i18n::index_of(&prefs.locale).unwrap_or_else(crate::i18n::detect_locale);
        self.locale = locale;
        crate::i18n::set_locale(locale);
        self.appearance = Appearance::from_index(prefs.appearance as usize);
        self.layout.bottom_h = LayoutField::BottomHeight.clamp(prefs.bottom_h);
        self.layout.bottom_offset = LayoutField::BottomOffset.clamp(prefs.bottom_offset);
        self.cf_account = prefs.cf_account.clone();
        self.cf_database = prefs.cf_database.clone();
        self.apply_send_settings(&prefs.send);
    }
}
