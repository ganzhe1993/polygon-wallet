//! The app's own controls: the type scale, layout, buttons, chips, feedback, overlays and the QR.
//!
//! These are built from Rune's primitives (`el`/`row`/`col`/`text`) rather than from
//! `rune-kit`'s components on purpose: the kit is sized for a desktop window (24–32-point buttons,
//! OpenCode's neutral tokens), while this app draws a 390-point phone column with 52/46-point actions
//! in its own palette. A control here reads `AppTheme` for every colour and `typography`/`metrics`
//! for every size, so one screen cannot bring its own look.
//!
//! `rune-kit` is still the right home for a control whose hard part is a state machine rather than a
//! paint: `TextInput`, `SortableList`, `Slider`, `SegmentedControl` and `Switch` are used directly.
//!
//! The modules stay private; `ui/mod.rs` re-exports them, so `ui::primary` and friends have one path.

mod typography;
mod layout;
mod controls;
mod chips;
mod qr;
mod feedback;
mod overlay;
mod color;

pub use typography::*;
pub use layout::*;
pub use controls::*;
pub use chips::*;
pub use qr::*;
pub use feedback::*;
pub use overlay::*;
pub use color::*;

