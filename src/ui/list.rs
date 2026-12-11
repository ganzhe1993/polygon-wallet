//! Wallet list: the public face of each single-key account on this device.
//!
//! The order is the user's, saved in each wallet's sealed profile (`Wallet::order`): a drag
//! commits a new rank for every row it shifts, and the move-to-top button is the same change
//! without a pin flag. The search box filters by name or address and swaps the draggable list
//! for plain result cards, because a drop inside a filtered list would be a hidden move.

use rune::tok::motion;
use rune::{Align, Color, El, col, el, row, text};
use rune_kit::{
    Kit, SortableItem, SortableKeyboardMode, SortableList, TextInput, watch_scroll_viewport,
};

use crate::app::State;
use crate::i18n;
use crate::t;
use crate::theme::{self, AppTheme, metrics};
use crate::ui::{self, icons};

mod card;

use card::{edit_card, open_card};

pub fn list(s: &State, t: &AppTheme) -> El {
    // Before the first answer the screen is only the loading mark. It stands alone on purpose:
    // no New button and no placeholder rows to be mistaken for wallets while a slow network (or
    // the tunnel it needs) holds the read.
    if s.loading && s.wallets.is_empty() {
        return ui::screen(s, "list", t, el(), loading(t), None);
    }
    let k = theme::kit(t.dark);
    let actions = actions(s, t, &k);

    // The cloud is the only source of wallets: an unreachable database must not read as "you
    // have no wallets". Loading is a plain line so the empty state does not flash first.
    if s.wallets.is_empty() {
        let mut items: Vec<El> = vec![actions];
        if let Some(error) = cloud_error_card(t, s.cloud_error) {
            items.push(error);
        }
        // "No wallets yet" is a conclusion, not a placeholder: it waits until the read has
        // actually answered with an empty list. While the read is in flight (or failed) the
        // line or the error card above is the whole answer.
        if s.cloud_error.is_none() && !s.loading {
            items.push(
                ui::empty(
                    t,
                    icons::wallet(26.0, t.brand),
                    t!("list.empty_title"),
                    t!("list.empty_body"),
                )
                .key("list/empty")
                .pt(metrics::PAD),
            );
        }
        return ui::screen(s, "list", t, el(), ui::body(items), None);
    }

    let query = s.search.text.trim();
    let editing = s.list_edit;

    // Browsing and search results are plain, tappable cards. Only the full list in reorder mode
    // becomes the sortable one: a drag among filtered rows would be a move in a list the user
    // cannot see, so the filter keeps the edit mode's shortcut but not its drag.
    if !query.is_empty() || !editing {
        let cards: Vec<El> = if query.is_empty() {
            s.wallets.iter().map(|wallet| open_card(t, wallet)).collect()
        } else {
            let mut cards: Vec<El> = s
                .wallets
                .iter()
                .filter(|wallet| wallet.matches(query))
                .map(|wallet| {
                    if editing {
                        edit_card(t, wallet, false)
                    } else {
                        open_card(t, wallet)
                    }
                })
                .collect();
            if cards.is_empty() {
                cards.push(
                    ui::empty(
                        t,
                        icons::search(26.0, t.brand),
                        t!("list.search_empty_title"),
                        i18n::tf("list.search_empty_body", &[("query", query)]),
                    )
                    .key("list/search-empty")
                    .pt(metrics::PAD),
                );
            }
            cards
        };
        return list_frame(
            s,
            t,
            actions,
            cloud_error_card(t, s.cloud_error),
            results(cards),
        );
    }

    // Reorder mode: only the affording controls are drawn, a click no longer opens a wallet, and
    // `SortableList` owns the drag (pointer and keyboard) plus edge auto-scroll.
    // `State::move_wallet` receives the committed indices and queues the new ranks.
    let items = s.wallets.iter().map(|wallet| {
        SortableItem::new(
            wallet.address.clone(),
            wallet.name.clone(),
            edit_card(t, wallet, true),
        )
    });
    let sortable = SortableList::new("list/wallets")
        .label(t!("menu.wallet"))
        .gap(metrics::PAD)
        // The scrolling viewport is the app's own (below), not the list's built-in one: it
        // reaches the bottom menu, the way the browsing list and every other screen's body do,
        // and it carries the trailing inset inside the scrolled content. A viewport of its own
        // still gives drags the geometry edge auto-scroll needs. Without `scroll_viewport_key`
        // the eager list lays every row past its box and cannot scroll at all.
        .scrollable(false)
        .scroll_viewport_key("list/scroll")
        // Alt+arrows reorder from the keyboard, and AccessKit gets the Move up/Move down
        // actions; nothing else is taken from the row because reorder mode has no press action.
        .keyboard_mode(SortableKeyboardMode::AltArrowsOnly)
        .items(items)
        .state(&s.list_order.wallets, |s: &mut State| {
            &mut s.list_order.wallets
        })
        .on_move(|s: &mut State, mv| s.move_wallet(mv.from_index, mv.to_index))
        .build(&k);
    let content = watch_scroll_viewport(
        col()
            .key("list/scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(Default::default())
            .child(
                col()
                    .w_full()
                    .pt(metrics::PAD)
                    .pb(metrics::PAD)
                    .child(sortable),
            ),
        "list/wallets",
    );
    list_frame(
        s,
        t,
        actions,
        cloud_error_card(t, s.cloud_error),
        content,
    )
}

/// The screen's fixed strip and an error banner above the scrolling rows, so the search box and
/// the edit button never scroll away from the list they act on.
fn list_frame(
    s: &State,
    t: &AppTheme,
    actions: El,
    error: Option<El>,
    content: El,
) -> El {
    // No bottom inset here: the scrolling viewport must reach the bottom menu, or a card that
    // scrolls past it stops 12 pt short and the strip underneath reads as a cut-off row floating
    // over the background. The inset lives on the scrolled content instead, like `ui::body`.
    let mut body = col()
        .key("list/body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(metrics::PAD)
        .child(actions);
    if let Some(error) = error {
        body = body.child(error);
    }
    ui::screen(s, "list", t, el(), body.child(content), None)
}

/// A scrolling stack of plain cards: the browsing list and the filtered results.
fn results(cards: Vec<El>) -> El {
    col()
        .key("list/results")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(Default::default())
        .child(
            col()
                .key("list/results/content")
                .w_full()
                .gap(metrics::PAD)
                .pt(metrics::PAD)
                .pb(metrics::PAD)
                .children(cards),
        )
}

/// The database's failure, as a card with Retry. It is drawn wherever the list is: an empty
/// read, a failed refresh above cached rows, and a filtered list all keep the same answer.
fn cloud_error_card(t: &AppTheme, error: Option<&'static str>) -> Option<El> {
    let error = error?;
    Some(
        ui::card(t)
            .key("list/cloud")
            .gap(metrics::PAD)
            .child(
                text(t!("list.cloud_failed"))
                    .font(ui::LABEL)
                    .color(t.text)
                    .w_full()
                    .wrap(),
            )
            .child(
                text(i18n::t(error))
                    .font(ui::CAPTION_LH)
                    .color(t.muted)
                    .w_full()
                    .wrap(),
            )
            .child(ui::primary(
                t,
                t!("common.retry"),
                "list/cloud-retry",
                true,
                |s: &mut State| s.retry_cloud(),
            )),
    )
}

/// One height for the whole actions strip. The search box sets it, and the two buttons beside
/// it match, so the row reads as one band instead of a field with small buttons floating in it.
const ACTION_H: f32 = 36.0;

/// The strip above the cards: New hugs the left edge, and the search box takes the rest.
///
/// Its top inset is the same 12 pt the scrolling content keeps above its first card, so the
/// search box sits evenly under the titlebar and above the list.
fn actions(s: &State, t: &AppTheme, k: &Kit) -> El {
    row()
        .key("list/actions")
        .w_full()
        .gap(metrics::PAD)
        .center_y()
        .pt(metrics::PAD)
        .child(soft_icon(
            t,
            t!("list.new"),
            "list/new",
            rune::icon(&icons::PLUS, 17.0).color(t.muted),
            false,
            |s: &mut State| s.start_create(),
        ))
        .child(search(s, t, k))
        .child(edit_button(s, t))
}

/// One icon button for the strip beside the search box, so New and the mode switch read as the
/// same control: a pale surface tile with a hairline border, never a solid brand block. `active`
/// only warms that tile with the brand wash (reorder mode is the one on-state here), so the strip
/// never grows a bright button that pulls the eye off the field.
fn soft_icon<F>(
    t: &AppTheme,
    label: impl Into<String>,
    key: &str,
    glyph: El,
    active: bool,
    on: F,
) -> El
where
    F: Fn(&mut State) + 'static,
{
    let base = el()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .size(ACTION_H, ACTION_H)
        .radius(10.0)
        .center()
        .hover_brightness(if t.dark { 1.12 } else { 0.96 })
        .press_brightness(0.94)
        .press_scale(0.94)
        .motion(motion::SNAPPY)
        .on_press(on)
        .child(glyph);
    if active {
        base.fill(t.brand_soft)
            .border(1.0, t.brand.alpha(if t.dark { 0.28 } else { 0.20 }))
    } else {
        base.fill(t.surface_2).border(1.0, t.line)
    }
}

/// The mode switch after the search box: a pencil enters reorder mode, a check leaves it. The
/// reorder controls (grip and move-to-top) exist only while it is on.
fn edit_button(s: &State, t: &AppTheme) -> El {
    let editing = s.list_edit;
    let label = if editing {
        t!("list.edit_done")
    } else {
        t!("list.edit")
    };
    let glyph = if editing {
        icons::check(15.0, t.brand)
    } else {
        icons::pencil(15.0, t.muted)
    };
    soft_icon(t, label, "list/edit", glyph, editing, |s: &mut State| {
        s.toggle_list_edit()
    })
}

fn search(s: &State, t: &AppTheme, k: &Kit) -> El {
    let mut field = TextInput::new(&s.search)
        .placeholder(t!("list.search_hint"))
        .label(t!("list.search"))
        .height(ACTION_H)
        .width(None)
        .leading_icon(&icons::SEARCH)
        .leading_icon_size(14.0)
        .input_mode(rune::InputMode::Search)
        .on_edit(|s: &mut State| &mut s.search);
    // Only a query has something to clear; an x over an empty box is a dead control.
    if !s.search.text.is_empty() {
        field = field.trailing(clear_search_button(t));
    }
    field
        .build(k)
        .key("list/search")
        .grow(1.0)
        .min_w(0.0)
}

/// The bare x at the field's trailing edge. `TextInput::clear_button` only mounts an action
/// button — it clears nothing unless `.on_action` does — and its kit style lays a hover wash
/// behind it, so this control is drawn here instead: no fill of its own (the field is the
/// surface), the ink brightening to answer the pointer. Keeping the caret in the field matters,
/// so a click clears the query without ending the edit.
fn clear_search_button(t: &AppTheme) -> El {
    let label = t!("list.search_clear");
    row()
        .key("list/search-clear")
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        // Tab reaches it, while a pointer press leaves focus in the field the user is editing.
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .size(28.0, 28.0)
        .center()
        .hover_brightness(if t.dark { 1.35 } else { 0.72 })
        .press_brightness(0.9)
        .on_press(|s: &mut State| s.clear_search())
        .child(icons::close(15.0, t.muted))
}

/// The first cloud read in flight, alone and centred: the app's own badge (the hexagon and its
/// keyhole, as in the desktop icon) inside a slow orbit, with the comet's head sweeping the ring
/// and a dimmer arc travelling the inner circle. A slow network — the D1 round trip needs
/// whatever tunnel the device uses to reach Cloudflare — reads as the app thinking, not as an
/// empty list. Every track is a renderer-owned loop on the shared clock: it asks for frames only
/// while it is on screen and stops when the read answers and this subtree leaves the tree.
fn loading(t: &AppTheme) -> El {
    /// Room for the ring, the badge and its glow.
    const STAGE: f32 = 176.0;
    const BADGE: f32 = 96.0;
    const MARK: f32 = 56.0;

    // One orbit layer: same square, same origin, so the arcs stay concentric as they turn.
    let orbit = |glyph: &'static rune::Icon, ink: Color, period: f64| {
        rune::icon(glyph, STAGE)
            .absolute(0.0, 0.0)
            .color(ink)
            .a11y_hidden()
            .role("presentation")
            .looping(rune::LoopSpec::rotation(period))
    };
    let badge = el()
        .absolute((STAGE - BADGE) / 2.0, (STAGE - BADGE) / 2.0)
        .size(BADGE, BADGE)
        .radius(BADGE / 2.0)
        .fill(t.brand)
        .shadow(10.0, 26.0, t.brand.alpha(0.22))
        // A breath, slower than the orbit, so the mark never looks frozen between turns.
        .looping(rune::LoopSpec::scale(2.6, 0.0, 0.97, 1.03))
        .a11y_hidden()
        .child(
            rune::icon(&icons::APP_MARK, MARK)
                .absolute((BADGE - MARK) / 2.0, (BADGE - MARK) / 2.0)
                .color(t.on_brand),
        );
    let stage = el()
        .key("list/loading-mark")
        .size(STAGE, STAGE)
        .role("progressbar")
        .label(t!("list.loading"))
        .child(
            rune::icon(&icons::ORBIT_RING, STAGE)
                .absolute(0.0, 0.0)
                .color(t.line_strong)
                .a11y_hidden(),
        )
        .child(orbit(&icons::ORBIT_TAIL, t.brand.alpha(0.30), 3.2))
        .child(orbit(&icons::ORBIT_HEAD, t.brand, 1.8))
        .child(badge);

    col()
        .key("list/loading")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(metrics::PAD)
        .child(stage)
        .child(
            // The mark above already carries this string as the progressbar's name; the
            // caption is the same sentence for the eye, so it is not announced twice.
            text(t!("list.loading"))
                .font(ui::CAPTION_LH)
                .color(t.muted)
                .w_full()
                .wrap()
                .align(Align::Center)
                .a11y_hidden(),
        )
}
