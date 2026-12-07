//! Drag-reorder state for the send picker's coin order.
//!
//! `SortableList` keeps its state machine across frames, and that state must live outside the
//! view. Like `list_order`, this module is the one place that holds a `rune_kit` UI type for
//! the app's state; only `ui::send_settings` reads it and only `State::move_send_asset` writes
//! the saved order.

use rune_kit::SortableState;

#[derive(Default)]
pub struct SendOrder {
    /// The three coin rows on the send-settings page.
    pub assets: SortableState,
}
