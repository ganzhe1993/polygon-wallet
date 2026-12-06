# The interface

This document describes what the app draws, how the screens connect, and which layer answers
each request. It is the map for the Rust UI; the product rules are in
`POLYGON_WALLET_TASK.md` and the engineering rules in `AGENTS.md`.

## What this build is

A single-signature Polygon PoS wallet. Each wallet is one EOA address; its key is sealed with the
one app-wide password and stored as an opaque record in the operating system's key vault. Creating,
sending, showing the key QR and writing a backup each ask for that password; the raw key exists
only inside a zeroizing buffer for that operation. The QR is the raw key once the gate passes;
the file backup is a standard Ethereum keystore JSON encrypted with the same password. The app
signs and broadcasts real transfers; the layers are:

| The interface asks for | The answer |
|---|---|
| the wallet list, balances, activity | public records in `src/store.rs`; live balances/nonce/fees over JSON-RPC in `src/chain.rs`; scenes draw one neutral, empty placeholder account and never save it |
| the app password | one Argon2id-derived key seals a random master (`src/seal.rs`); the master seals every wallet key |
| a new wallet's address | `keys::ensure_master` + `keys::create_wallet`; only the sealed record goes into `keystore::Vault` |
| signing, revealing a key and deleting a key | `keys::wallet_key` over `keystore::Vault`; `keystore::platform()` is `None` on a target with no backend |
| exporting a key for backup | `ui::qr` paints the raw key after the password gate; `src/backup.rs` writes a standard Ethereum keystore v3 JSON |
| broadcast | EIP-1559 construction and signing in `src/evm.rs`, broadcast and receipt polling in `src/chain.rs` |

There is no password gate at app launch and no pairing. The password is entered at wallet
creation and before each send, QR reveal or file backup. The backup is local only: the app never
uploads it, and there is no in-app restore page yet. The settings page has security (the app
password), language, the bottom-bar block, and about.


The phone frame is 390 × 844, not resizable, centred (`.centered().fit_content_height()`
with `WindowOptions { resizable: false, .. }`), and every screen is laid out for that one
size. On desktop the window opens at the band plus the phone up front (headless scenes use the
bare phone), so the first content fit cannot append the band below a centred phone: Wayland does
not recentre that fit, and the extra height could put the bottom menu off-screen. The window draws
its own titlebar band above the phone (`ui::titlebar`, `metrics::TITLEBAR_H`): the band drags
the window and carries only Minimize and Close, because a fixed frame has nothing to maximize.
`App::titlebar(..).controls(false)` keeps the system's caption buttons off it, and `State::tick`
restores the window if a titlebar double click gets it maximized anyway.

## Navigation chrome

Every screen shares the same frame (`ui::screen`): an optional **title bar**, a scrollable body
that also holds the screen's main actions, and an always-on **bottom menu** (`menu`, keys
`menu/wallet` / `menu/settings`). There is no top navigation menu. The bottom menu has two large
buttons; tapping one goes to that menu's page. Tapping the entry for the page already showing
glides that page's body back to the top instead of rebuilding it, so the active tab doubles as
"back to top". It is present on all screens, including the flow pages.

Only flow pages that cannot be split use the **title bar** (`header` with a back chevron) —
Create, Receive, Send, Backup and Password. The back chevron returns to the screen that started
the action (Send returns to the wallet home; Backup steps back to its method list, then Home;
Password returns to the app settings). The wallet list, Home and the app settings start directly
with their content: no title, no tabs.

`State::menu()` in `src/app.rs` is the only navigation mapping: every screen belongs to either
the 钱包 or the 设置 bottom menu. Adding a page means adding a `Screen` variant and wiring it in
`view.rs`; there is no tab registry to update.

| Bottom menu | Screens behind it |
|---|---|
| 钱包 (`Menu::Wallet`) | Wallet list, Home, History and the wallet flows |
| 设置 (`Menu::Settings`) | App settings — security, language, bottom-bar block, about |

The bottom bar reads its geometry from `State::layout` (`UiLayout`): height and content vertical
offset, adjustable in the **app settings** page with a slider and −/+ steppers. The default
height is 70 px (`metrics::MENU_H`) with zero offset. The bar centres its content by default; the offset
is a visual shift, so the bar box itself stays in layout and hit tests follow the content. The
chosen height and offset, like the chosen language, are written to `prefs.json` beside the public
wallet records and restored on the next launch.

## Screens

| Screen | Key | Top | Main actions (in body) | Notes |
|---|---|---|---|---|
| Wallet list | `screen/list` | none (content starts at the top) | New, hugging the right edge of the first row, with the wallet count on its left | start screen; opens with the public records saved on this device, empty on a first run; no tagline row, no card avatars; wallet names are green; tapping a card opens Home directly and refreshes it |
| Create wizard | `screen/create` | step title + back + "Step n of 3" | Continue / Create wallet / Open wallet + Back to wallets | `name → password → vault → progress → done`; the password step sets the one app-wide password, the vault step creates and seals the key |
| Home (wallet detail) | `screen/home` | none (wallet name row in the content) | Receive / Send / Refresh / Back up private key / Remove from this device | balance card (POL, USDT and USDC, with the refresh button), activity, backup, danger zone; opening the wallet starts a live refresh |
| Backup | `screen/backup` | title + back | Continue / Show as QR code / Save keystore file / Unlock / Done / Cancel | warning → method → password gate → QR or keystore file; the QR step holds the raw key only while it is on screen |
| History | `screen/history` | title + back | Load more / Try again | paginated full activity, newest first; five recent transfers preview on Home and **See all** opens this page; the last page ends with a quiet "End of history" |
| Receive | `screen/receive` | title + back | Copy address | QR code of the EOA address, the full address in two lines, single-signature note |
| Send | `screen/send` | title + back | Review / Sign and send / Try again + Cancel | `compose → review → signing → sent | failed`; review asks for the app password |
| Password | `screen/password` | title + back | Set password / Change password + Cancel | set the first app password or change it; change requires the current password |
| App settings | `screen/app-settings` | none (content starts at the top) | — | security (app password set/not set, change), language, bottom-bar height and content position, about (version, key storage) |

Flow pages (create, receive, send and backup) keep their header title, which is the back bar, not
a content title. The list, Home and app settings have no top bar at all.

Two layers float above the current screen, both rendered by `view.rs` as siblings of it:

- the toast — raised by copy and other small confirmations, expires through `tick`;
- `sheet` — the remove-wallet confirmation, opened from the wallet detail page; it can only be
  answered (`home/remove-confirm` / `home/remove-cancel`), and dismissing it cancels. Every
  dialog is a centred panel 90% of the phone width (`90vw`) over a dimmed scrim, never a
  bottom sheet.

Receive is a full page, not a sheet: Home's **Receive** opens `screen/receive` and its header
chevron returns Home. `tx.copy` writes the address to the clipboard and raises the toast.

## State machine

`src/app.rs` owns one `State`: current screen, the wallets, the selected wallet, the chain
(always Polygon mainnet, shown read-only), the locale, the forms and the timers. Screens never
talk to each other; they call methods on `State`, and the root view re-renders from
`state.screen`.

```
menu 钱包 ──▶ List
menu 设置 ──▶ App settings ──App password──▶ Password (set | change) ──back──▶ App settings

List ──tap wallet──▶ Home (public data, no gate)
Home ──See all──▶ History ──header back──▶ Home
Home ──Receive──▶ Receive ──header back──▶ Home
Home ──Send──▶ Send ──password──▶ signing ──header back──▶ Home ──failed──▶ Send (retry / cancel)
Home ──Back up──▶ Backup (warning → method → password → QR | keystore) ──back──▶ Home
Home ──Remove──▶ confirmation sheet ──confirm──▶ List
List ──New wallet──▶ Create (name → password → vault → progress → done) ──done──▶ Home
```

Every wallet is one EOA on Polygon mainnet, so Home and the list always read that one address and
balance. There is no wallet-settings page. The chain is a read-only pill (`ui::network_pill`) in
the wallet name row; no switch and no per-network records exist.

### Creating a wallet

`CreateStep` is an enum, not a set of booleans. `create_next()` is the single gate for the
wizard: each step validates and either advances or sets `create.error` to a **key**
(`create.name_required`), which `error_text()` renders.

1. **Name** — a display name that stays on this device.
2. **Password** — sets the one app-wide password (at least eight characters, typed twice). It
   encrypts every wallet on this device; forgetting it means the wallets cannot be recovered.
3. **Vault** — explains the model: one key, sealed with the app password and stored in the
   system vault. With no backend the step says so and the create button is disabled.
4. **Progress** — two rows: *key encrypted and stored*, *address ready*. Entering this step
   starts a worker that opens or creates the master, generates the key, seals it and stores the
   record; a wrong password returns to the password step with an error.
5. **Done** — the public record is saved and inserted first in the list; Home opens on it.

## Sending: one signature, one broadcast

There is exactly one signing path:

```
compose → review → [this device's key] → [broadcast] → sent → receipt
```

`SendStage` tracks the stage; `SignPhase` (`Signing`, `Broadcast`) drives the two-row progress
track. Review asks for the app password. `confirm_send` clears the typed password and starts the
worker in `src/app.rs`: it opens the master with the password, reads a fresh nonce and fee
market, builds an EIP-1559 transaction (`src/chain.rs`), unlocks the wallet key only for the
signature and calls `eth_sendRawTransaction`. A wrong password stops before broadcast with
`send.err_password_*`; no master stops with `send.err_locked_*`. The worker reports progress
through a channel and `tick` applies it; no network or key call happens in `view` or `poll`. A
broadcast success moves to
`SendStage::Sent` with the real hash; the screen then shows *waiting for confirmation* until the
receipt arrives, *confirmed on Polygon* after a successful receipt, or *reverted on Polygon* if
the receipt failed. The worker polls for about a minute; if it gives up without an answer the
Sent page offers **Check status**, which asks for the same receipt again without re-signing or
re-broadcasting. A reverted receipt removes the optimistic local row added at broadcast: the fee
was spent but no value moved, so it is not activity. A failure before broadcast offers **Try
again** and **Cancel**.

Validation before review lives in `send_problem()`: address shape (`send.err_address`), amount
within balance (`send.err_amount`), a fee reserve for POL on native sends and for the fee market
on token sends (`send.err_fee`), and sending to yourself (`send.err_self`). It returns
`Option<&'static str>` — the key, not the sentence. `send_hint()` hides the red line until either
field has input, so an untouched form does not open in an error state; `send_problem()` still
gates **Review**. The review fee preview uses the last
snapshot's `max_fee_per_gas` and the conservative fixed gas constant (21,000 native / 65,000
token); before signing the worker re-reads the fee market and asks `eth_estimateGas` for the
actual transfer, adding 10% headroom. If the node refuses the estimate, it falls back to the
constant.

## Transaction history

Home shows the five most recent transfers, newest first. A failed (reverted) transaction is
not a transfer: `chain::parse_activity` drops explorer items whose status is not `ok`, and a
reverted send removes its own optimistic row. **See all** opens
`screen/history`, which keeps its own accumulated list separate from the preview and the saved
wallet record. A wallet's first page is the one the home refresh already read; **Load more** asks
for older pages one at a time.

`chain::Chain::activity(address, cursor)` returns an `ActivityPage`: the transfers plus an opaque
`next` cursor. Blockscout v2 paginates through the `next_page_params` object it returns, so the
cursor is that object as a query string; native transactions and token transfers paginate
independently and the cursor carries both. A failed page keeps the previous cursor, so **Try
again** asks for the same page instead of skipping it. When both endpoints answer without a
`next_page_params`, the page ends and the screen says so; a wallet with nothing yet gets the
empty state. The RPC log fallback has no cursor: it sees only the last few thousand blocks and is a
single page.

## Keys and removal

A wallet record holds only public data: address, name, balances and activity. There is no key
field anywhere in `model.rs` or `store.rs`. The vault stores opaque sealed records:

- the app-wide password (Argon2id) seals a random master record;
- the master (XChaCha20-Poly1305) seals each wallet key, bound to its address.

The platform vault holds the records:

- Linux: Secret Service (the desktop keyring)
- macOS / iOS: Keychain
- Windows: Credential Manager
- Android: Android Keystore, with the record wrapped by a Keystore-held AES key
  (`android-native-keyring-store`; the JNI bridge in `src/android_jni.rs` supplies the
  `Application` context)

`src/keystore.rs` only stores, loads and deletes opaque records; `src/keys.rs` handles the
master and wallet envelopes; `src/seal.rs` is the Argon2id + XChaCha20-Poly1305 layer. Signing
and the QR reveal read the key into a zeroizing buffer for one operation and drop it. It is never
written to a file, an environment variable, a log, the clipboard or the network. A target without
a vault reports `VaultError::Unavailable` rather than falling back to a file. There is no
password reset: losing the app password loses the wallets.

**Remove from this device** opens the confirmation sheet. On confirm, `State::remove_wallet`
asks the vault to delete the sealed record first (when a backend exists), then drops the public
record and returns to the list. The copy warns that the key is gone and any remaining balance must
be sent first. A backup the user already made is a separate copy that removal does not touch.

### Backup

**Back up private key** on the wallet detail page opens `screen/backup`. The warning is a gate:
no method is reachable until `backup/acknowledge` is pressed. Both methods then ask for the app
password.

- **QR** (`backup/method-qr` → `backup/qr-password` → `backup/unlock-qr`) opens the master and
  wallet key on a worker, then paints the raw `0x` + 64-hex key with `ui::qr` (`backup/qr`).
  The password gates the screen, not the code: anyone who sees the QR has the key.
  `common.done` clears `BackupForm.secret`.
- **File** (`backup/method-file` → `backup/password` → `backup/save`) verifies the app password
  on a worker and writes a standard Ethereum keystore v3 JSON. `backup/save` opens the native
  Save dialog (suggesting `backup.save_dialog_title` and `polygon-wallet-<address>.json`), then
  writes on a worker to the chosen path and shows it (`backup/path`) with `backup/copy-path`.
  Cancelling the dialog writes nothing; a dialog that cannot open reports
  `backup.dialog_failed`. Desktop targets ask with the downloads folder as the starting
  directory; mobile targets write into the app data directory's `backups/` without a dialog.

The keystore is PBKDF2-HMAC-SHA256 (262144 rounds), AES-128-CTR and a Keccak-256 MAC — the
standard shape MetaMask/Geth import. The same app password is the file password; a password
change does not rewrite backups already made. There is no in-app restore page yet.

## Language

Nine locales: `en` (source and fallback), `zh-CN`, `zh-TW`, `hi`, `es`, `pt`, `ru`, `ja`, `ko`.
The picker lists them in that order.
`locales/app/*.json` are flat catalogs; `build.rs` compiles them into `OUT_DIR/locales.rs` and
**fails the build** if a locale is missing a key or has a different set of `{{placeholders}}`.

- `t!("key")` — a literal key, checked by `scripts/check-keys.py`.
- `i18n::tf("key", &[("name", ..)])` — placeholders.
- `tn!("plural.key", n)` — CLDR plural, with `.one/.other` (and `.few/.many` for Russian) in the
  catalogs; `i18n::plural()` decides the category from the locale. Portuguese and Hindi count 0
  and 1 as `one`; Chinese, Japanese and Korean use `other`.
- Amounts use the active locale's number style (`model::number_style`): `1.234,5` in ru/es/pt,
  `1,23,456.5` in hi. `model::parse_amount` reads the locale's decimal mark and grouping, and
  refuses a misplaced group mark instead of silently changing the value.
- Keys built at runtime (`Network::name_key()`, `SendFailure::body_key()`) are invisible to the
  checker, so `model.rs` has a test that every key those functions return resolves.

The current locale is process-wide. At startup `State::default` uses the tag saved in
`prefs.json` when there is one; otherwise it picks the first supported tag from the system
locale (`sys-locale`, then the Linux variables `LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`)
via `i18n::detect_locale()`, falling back to English. `State::set_locale` switches it, remembers
the choice and rebuilds the view; tests that touch it hold `i18n::test_guard()` so parallel tests
cannot interleave.

Adding a language: create `locales/app/<tag>.json` with every key from `en.json`, add the tag
and its `NATIVE_NAMES` entry to `src/i18n.rs` and to `LOCALES` in `build.rs`, then run
`cargo test && python3 scripts/check-keys.py`.

## Look

`src/theme.rs` holds every colour and size in one `AppTheme`: `bg`, `surface`, `surface_2`,
`line`, `text`, `muted`, `faint`, `brand`, `on_brand`, `warn`, `ok`, `danger` and their soft
variants. Dark and light both come from `theme(dark)`; the app follows the system appearance
(`cx.system_dark()`). `metrics` holds `PAD`, `CARD_RADIUS`, `HEADER_H`, so a screen is built from
the same padding and rhythm everywhere. Both appearances are checked with `--theme light` /
`--theme dark`; the light greys are darker than the dark ones because the same value would fall
under 4.5:1 on white.

Text styles (`ui::DISPLAY/TITLE/HEADING/BODY/BODY_LH/LABEL/CAPTION/CAPTION_LH/MICRO/MONO`) are
the only sizes used. **Text never wraps by itself** — a sentence is `.w_full().wrap()`, an
address is `.w_full().wrap_anywhere()`, a one-line label is `.truncate()`. This is the single
most common way a screen breaks here; see `AGENTS.md`.

Icons are drawn (`src/ui/icons.rs`): vector shapes in a 20 × 20 box, `.a11y_hidden()` on the
canvas, so the control around them carries the label.

The receive and private-key QRs are generated by `qrcodegen` (a dependency-free Rust crate) and painted by
`ui::qr`: `canvas_with` turns dark modules into `Shape::rect` ops, which Rune draws as crisp
GPU rects. The element owns a white field and a four-module quiet zone, so it scans in both
themes; the shape builder is cached by size and scale. `Runtime` does not need a texture or a
state field for it. The `receive` scene's `--snap` was decoded with an independent QR reader
and returned the exact account address. The backup QR uses the same painter on the private key.

## Scenes

Every screen and every interesting sub-state has a fixture that needs no password, no network
and no clock (`SCENES` in `src/lib.rs`):

```
list          home            history              send              settings-app
list-empty    home-activity   history-empty        send-review       zh-cn
              home-rename     history-end          send-signing      ru
              home-remove     history-error        send-sent         hi
              receive                              send-error
              backup-warning  backup-options       backup-qr
              backup-file     backup-saved
create-name   create-vault    create-progress      create-done
```

Every scene must render (`every_screen_has_a_scene_that_renders`). Each fixture sets
`State::is_scene`, which turns every persistence path into a no-op: `--scene` runs in a normal
window beside the live app, so a placeholder must never overwrite the real wallet list or the
remembered settings.

## Checking a change

```sh
./dev.sh                   # watch: rebuild and reopen the window on save
./dev.sh --once            # build and open the window once
./dev.sh --scene send      # jump straight to a scene, no click-through
./dev.sh --check           # the three gates below in one command
cargo check && cargo test
python3 scripts/check-keys.py
cargo run -- --snap /tmp/x.png --scene <name> --settle --scale 2   # then look at the PNG
cargo run -- --tree /tmp/x.json --scene <name> --settle            # keys, roles, labels, rects
./android.sh --build-only --abi x86_64                             # APK for an emulator/device
```

Tests drive the real `Runtime` (`rt.frame`, `rt.find`, `rt.pointer_down/up`, `rt.paste`) and
assert on both state and presented geometry. Three habits they encode, all learned the hard way:
set `rt.poll = Some(poll)` (it is not part of `Runtime::new`), call `rt.invalidate()` after
writing `rt.state` directly, and `rt.settle_all()` before tapping because `find` returns the
layout position while the pointer picks the presented one.

## Not built yet

The desktop path is real; these remain:

1. **iOS packaging**: the Keychain backend compiles for iOS, but the app has no iOS entry point
   or Xcode project yet.
2. **history beyond the explorer**: Blockscout supplies the paginated history described above.
   Without it, the RPC log fallback only sees the last few thousand blocks and cannot see native
   POL transfers; a native send is recorded locally when this wallet makes it. An indexer API
   key/configuration is not part of the app.
3. **platform packaging**: mobile entry points, keychain permissions and signing.
4. **restore**: export exists (QR and encrypted file), but there is no in-app import/restore
   page yet; a backup restores on another wallet that accepts the QR key, and the file format is
   fixed for a future flow.