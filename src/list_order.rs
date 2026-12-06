//! Drag-reorder state for the wallet list.
//!
//! `SortableList` drives a pointer or keyboard reorder through an explicit state machine that
//! has to outlive a frame. It lives in `State` (through this module) rather than in `app.rs`
//! so the app's state machine stays free of framework UI types: only `ui::list` reads it, and
//! only `State::move_wallet` writes the wallet order.

use rune_kit::SortableState;

#[derive(Default)]
pub struct ListOrder {
    /// The one sortable list of wallet rows. Search results are drawn as plain cards because
    /// dragging a filtered row would be a move in a list the user cannot see.
    pub wallets: SortableState,
}
