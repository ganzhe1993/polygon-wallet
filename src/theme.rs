//! The app's colours and metrics: one palette per appearance, and the `rune-kit` kit built from
//! it so stock controls match the hand-built ones.

use rune::Color;
use rune::color::{hex, oklch};
use rune_kit::{Kit, PaletteSeed};

/// Colours the screens paint with. `tok::Theme` covers the framework's neutral controls;
/// this adds the brand, the surfaces a phone UI needs, and the state colours.
#[derive(Clone, Copy)]
pub struct AppTheme {
    pub dark: bool,
    pub bg: Color,
    pub sunken: Color,
    pub surface: Color,
    pub surface_2: Color,
    pub line: Color,
    pub line_strong: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub brand: Color,
    pub brand_soft: Color,
    pub on_brand: Color,
    pub warn: Color,
    pub warn_soft: Color,
    pub ok: Color,
    pub danger: Color,
    pub danger_soft: Color,
    pub shadow: Color,
}

fn c(spec: &str) -> Color {
    hex(spec).expect("theme colour literal")
}

pub fn theme(dark: bool) -> AppTheme {
    if dark {
        let brand = c("#8B5CF6");
        AppTheme {
            dark,
            bg: c("#08090D"),
            sunken: c("#05060A"),
            surface: c("#13151C"),
            surface_2: c("#1B1E27"),
            line: Color::WHITE.alpha(0.07),
            line_strong: Color::WHITE.alpha(0.13),
            text: c("#F4F5F8"),
            muted: c("#949BAA"),
            faint: c("#666D7C"),
            brand,
            brand_soft: brand.alpha(0.16),
            on_brand: c("#FFFFFF"),
            warn: c("#F5A524"),
            warn_soft: c("#F5A524").alpha(0.15),
            ok: c("#3DD68C"),
            danger: c("#FF5F66"),
            danger_soft: c("#FF5F66").alpha(0.14),
            shadow: Color::BLACK.alpha(0.45),
        }
    } else {
        let brand = c("#7239E0");
        AppTheme {
            dark,
            bg: c("#F3F2F7"),
            sunken: c("#E9E7EF"),
            surface: c("#FFFFFF"),
            surface_2: c("#F7F6FA"),
            line: Color::BLACK.alpha(0.07),
            line_strong: Color::BLACK.alpha(0.12),
            text: c("#14151A"),
            // On white, the dark palette's greys fall under 3:1. These keep the same ladder —
            // ink, then secondary, then metadata — above 4.5:1.
            muted: c("#565C6A"),
            faint: c("#6C7280"),
            brand,
            brand_soft: brand.alpha(0.10),
            on_brand: c("#FFFFFF"),
            warn: c("#A96400"),
            warn_soft: c("#F5A524").alpha(0.18),
            ok: c("#0F7A52"),
            danger: c("#CE3A45"),
            danger_soft: c("#CE3A45").alpha(0.09),
            shadow: Color::BLACK.alpha(0.10),
        }
    }
}

/// The `rune-kit` components on this palette: same brand accent, same surfaces, same ink.
pub fn kit(dark: bool) -> Kit {
    let t = theme(dark);
    let mut kit = Kit::from_palette(PaletteSeed {
        bg: t.bg,
        fg: t.text,
        accent: t.brand,
    });
    kit.dark = dark;
    kit.c.page = t.bg;
    kit.c.bg_base = t.surface;
    kit.c.bg_deep = t.sunken;
    kit.c.layer_01 = t.surface;
    kit.c.layer_02 = t.surface_2;
    kit.c.layer_03 = t.line;
    kit.c.text_base = t.text;
    kit.c.text_muted = t.muted;
    kit.c.text_faint = t.faint;
    kit.c.icon_base = t.text;
    kit.c.icon_muted = t.muted;
    kit.c.border_muted = t.line;
    kit.c.border_base = t.line_strong;
    kit.c.bg_accent = t.brand;
    kit.c.text_accent = t.brand;
    kit.c.icon_accent = t.brand;
    kit.c.knob_on = t.on_brand;
    kit.c.border_focus = t.brand;
    kit
}

/// The screen metrics. Spacing is one step — `PAD` — so every gap, padding and inset in
/// the app lands on the same 12 pt grid.
pub mod metrics {
    pub const PAD: f32 = 12.0;
    pub const CARD_RADIUS: f32 = 18.0;
    pub const HEADER_H: f32 = 48.0;
    /// The desktop window's own titlebar band, above the fixed 390 x 844 phone frame.
    pub const TITLEBAR_H: f32 = 36.0;
    /// Default height of the bottom menu, the starting point of the app settings slider.
    pub const MENU_H: f32 = crate::model::DEFAULT_MENU_H;
    /// The bottom menu's icon. The buttons carry no caption, so the glyph alone shows the tap
    /// target and is sized to the bar rather than to a line of text.
    pub const MENU_ICON: f32 = 28.0;
}

/// The brand gradient used by the balance card and the primary button's sheen.
pub fn brand_gradient(dark: bool) -> [Color; 2] {
    let t = theme(dark);
    [t.brand, oklch(0.55, 0.17, 296.0)]
}
