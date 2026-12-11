# Polygon Wallet — agent rules

A cross-platform Rune app (Windows, Linux, macOS, iOS, Android): plain Rust views, GPU-rendered,
checked headlessly. It draws a **single-signature Polygon PoS wallet** in a 390-point-wide
column: a fixed 390 × 844 window on desktop (centred, not resizable), the whole screen on a phone,
and a fixed-width, full-height column on a tablet. Each wallet is one EOA. Every wallet row — its
sealed key and its sealed profile — lives in a **Cloudflare D1 database this client reads and
writes directly**, with no worker in between. The two secrets that make that possible, the
wallet password and the Cloudflare API token, are stored in the operating system's key vault,
which is also the app's encryption layer; the setup gate refuses to run without both. The raw
key exists only in a zeroizing buffer for one operation. The backup is a standard Ethereum
keystore JSON. This file is about **this** app; the framework it compiles against is the sibling
Rune checkout `../rune` (`D:\web\rune` here; see **Finding Rune answers**), with
`crates/rune/README.md` and `examples/` for the framework, and `crates/rune-kit/README.md` for
components.

The screens, their keys and the state machine live in `src/ui/`, `src/view.rs` and
`src/app.rs`; key storage is `src/keystore.rs` + `src/seal.rs`. A screen that disagrees with
this file's rules is a bug, not a variant.

## Where rules live

Keep this file for stable, project-wide agent rules. Put concrete feature-implementation design —
especially counterintuitive choices — in a comment at the relevant code, not in this file; explain
why it is written that way so readers do not accidentally change it through not understanding.

## Commands

```sh
./dev.sh                                      # watch + restart: rebuild and reopen on save
./dev.sh --once                               # build and open the window once
./dev.sh --scene send                         # open straight on a scene (still watched)
./dev.sh --scene home --snap /tmp/home.png    # headless picture, no window
./dev.sh --watch --check                      # re-run the gates on every save
./dev.sh --check                              # the gates: check + test (keys included) + clippy
./dev.sh --list                               # every scene name
./dev.sh --release                            # optimised build (needs features = ["tooling"] to snap)
scripts\run-wallet.cmd                        # Windows: build + open the window (dev.sh --once)
scripts\run-wallet.cmd -Watch                 # Windows: rebuild + reopen on every save (cargo-watch)
scripts\run-wallet.cmd -Scene send            # Windows: open straight on a scene
scripts\run-wallet.cmd -Check                 # Windows: the gates (check + test + clippy)
scripts\run-wallet.cmd --scene home --snap C:\tmp\home.png   # headless picture
./android.sh --build-only --abi x86_64        # APK in target/android/polygon-wallet/x86_64/
./android.sh --abi x86_64                     # build + adb install + launch (needs ANDROID_HOME)
scripts\android-emulator.cmd                  # Windows: start the emulator + build/install/launch
cargo check --all-targets && cargo test       # must pass before any handoff
cargo clippy --all-targets --no-deps -- -D warnings   # no warnings in this crate
scripts/reset-app-state.sh                    # stop the app + clear its state dirs (clean manual run)
scripts/reset-vault.sh                        # delete the vault's app password + CF token (Linux/macOS)
scripts/reset-vault.cmd                       # same on Windows; add -DryRun to preview
rune dev                                      # hot-patch src/view.rs + src/ui/**
cargo run -- --list-scenes
cargo run -- --snap /tmp/home.png --scene home --settle --scale 2
cargo run -- --tree /tmp/home.json --scene home --settle
cargo run -- --snap /tmp/home.png --scene home --settle --scale 2 --theme light
```

**改完代码不要手动启动应用。** 开发时自动重启一直在跑（`./dev.sh`）：保存即重建、
重启窗口并显示最新界面，再手动开一个只会多出一份。需要看画面时用上面的 `--snap`
无窗口截图（自动单次）。确实要单独开一次窗口用 `./dev.sh --once`。
Windows 上用 `scripts\run-wallet.cmd`（PowerShell 版 dev.sh，说明见 `scripts\README.txt`）：
默认只构建并开一次窗口，`-Watch` 才盯保存；其余参数（`-Scene`、`--snap`、`--tree`、`-Release`、
`-Check`、`-List`）照传，未知参数原样交给程序。

**测试前先关掉已经开着的程序，不要再开一份。** 一个还开着的窗口会锁住
`target/debug/polygon-wallet.exe`，让 `cargo run -- --snap` 直接失败。这时不要把旧 exe 改名、
不要另指 `CARGO_TARGET_DIR`、更不要再开一个窗口：先按进程表把那份实例关掉
（`Stop-Process -Id <pid>` / `taskkill /PID <pid>`），再用同一个二进制跑一次。`./dev.sh` /
`scripts\run-wallet.cmd -Watch` 的守望进程本身留着（它负责重建），关的只是它跑起来的那份窗口和多余
实例；关之前看一眼 `git status`，别把别人正在进行的工作连同窗口一起关掉。

Keep iterated code in `src/view.rs` and `src/ui/`: `rune dev` hot-patches function bodies
(and value-only `const`s) while preserving state and scroll. A signature, struct/type, `static`,
import, trait impl, layout/discriminant `const` or dependency edit forces a rebuild and relaunch;
`rune.toml` lists the patched globs. State that must survive a patch lives in `State`, not in a
view helper.

Every other flag goes to the binary untouched (`--at`, `--script`, `--frames`, `--tree-at`,
`--crop KEY`, `--trace`, `--video`, `--html`, `--theme dark|light`); the full list and worked
examples are in the pinned checkout's `crates/rune/README.md` → **Agent tooling** and
`crates/rune/src/tooling/args.rs`. Debug builds include the headless flags; a release build needs
`features = ["tooling"]`. A headless run skips `on_ready` unless `--realtime`, so scene fixtures
must not depend on it. `--scale 2` on 390 × 844 writes a 780 × 1688 PNG: crop it
(`convert in.png -crop 780x120+0+1080 +repage out.png`) and **look** at the region you changed.
`--size 768x1024` (with `--snap`/`--tree`) widens the headless viewport: on Linux that is the
tablet layout; Windows/macOS still draw the desktop band, because `App::titlebar` supplies their
chrome insets. On Linux, `--size 844x390` is a landscape phone.

## Shape

```
src/lib.rs       composition root: modules, poll, AppSpec/start, SCENES registration
src/scenes/      headless scene fixtures, one file per screen group (no key, network or clock)
src/tests/       Runtime tests, one file per feature, with testkit.rs helpers
src/main.rs      desktop entry point; calls the library's start()
src/android_jni.rs  the one JNI module: hands the JavaVM + Application to ndk-context
src/view.rs      fn view(s: &State, cx: &mut Cx<State>) -> El, plus the toast/sheet layers
src/ui/mod.rs    re-export layer: private kit/chrome modules, public screen modules
src/ui/kit/      design system: typography, layout, controls, chips, qr, feedback, overlay, color
src/ui/chrome.rs titlebar, header, bottom menu, screen/frame, swipe-back and the gate wrapper
src/ui/home.rs   wallet-home module root: dashboard, balance, receive, activity, detail, send
src/ui/home/     the wallet screens and the send field widgets
src/ui/list.rs   wallet-list module root: states, search, reorder mode
src/ui/list/     the wallet card (card.rs)
src/ui/*.rs      one file per screen group: create, scan, backup, settings, lock, setup,
                 password, guide, icons
src/app.rs       module root: Screen/Menu/State/Default, shared accessors and type re-exports
src/app/         tick plus one file per feature (lock, setup, list, create, home, send, scan,
                 backup, password, settings, wallets, persist, sync, load) and send/worker
src/model.rs     pure-types module root: constants, Appearance, Network, Asset and the re-exports
src/model/       amounts (locale number style), wallet records, send vocabulary, address/time helpers
src/qr.rs        offline QR decode (PNG/JPEG or camera RGBA), no Rune types: the send scanner's codec
src/scan.rs      one scan session: Pixels preview, Latest results, camera stop/start flags
src/camera/      cross-target capture: nokhwa on desktop, AVFoundation on iOS, none on Android
src/keystore.rs  the only secret store: Vault trait + platform backends for the password and token
src/keys.rs      the password envelope and wallet rows over the vault and the cloud store
src/seal.rs      app-password envelope: Argon2id + XChaCha20-Poly1305; no Rune types
src/backup.rs    standard Ethereum keystore v3 JSON export/read and destination; no Rune types
src/evm.rs       secp256k1 address derivation, Keccak, RLP, EIP-1559 and ERC-20 calldata
src/chain.rs     chain seam: Fees/Snapshot/Receipt/Activity* types and the Chain trait
src/chain/       live RPC client, Blockscout/log activity decoding, tx builder, test fake
src/remote.rs    cloud-store root: RemoteError/Row/Remote trait and the re-exports
src/remote/      the D1 REST client (one statement per request) and the in-memory test store
src/store.rs     the wallet profile codec (name, cached balances and activity); no keys
src/prefs.rs     remembered language, bottom-bar layout and the Cloudflare account/database ids
src/theme.rs     AppTheme (dark/light), Kit, metrics, gradients
src/i18n.rs      t!/tn!/tf over the catalogs, process-wide locale, test_guard
build.rs         locales/app/*.json → OUT_DIR/locales.rs; fails on a missing key or placeholder
locales/app/     en (source + fallback), zh-CN, zh-TW, ko, ja, ru, es, pt, hi
src/tests/keys.rs      code ↔ catalogs checker (part of cargo test)
android/         AndroidManifest + launcher icons (package dev.polygon.wallet)
android.sh       no-Gradle APK build / install / launch (mirrors rune's android-run.sh)
```

The app, home, list, model, chain and remote modules use Rust's file+directory form
(`src/app.rs` + `src/app/`, and the same for `ui/home`, `ui/list`, `model`, `chain`,
`remote`), with the root file re-exporting what the split-out files define, so the existing
`app::X`, `home::X`, `model::X` and `chain::X` paths stay valid. `impl State` is split across `src/app/<feature>.rs`; methods called from `tick` or a
sibling feature are `pub(super)`. The UI kit modules are private and `ui/mod.rs` re-exports
them, so `ui::primary` and friends keep one public path.

Soft budget: a production file is ~450 lines; the documented exceptions are `app.rs` (≤ 600),
`app/tick.rs` (≤ 250) and `lib.rs` (≤ 200). A screen file that grows past 450 gets another
functional seam, not a rename.

The crate is a library (`cdylib` + `rlib`) plus a thin desktop binary, so the same state and
views run in the desktop window and in the Android `RuneActivity`. `#![deny(unsafe_code)]` at
the crate root, with `src/android_jni.rs` the single `allow(unsafe_code)` exception (see
Platforms).
`src/model.rs`, `src/evm.rs`, `src/chain.rs`, `src/store.rs`, `src/backup.rs`, `src/qr.rs` and
the shared half of `src/keystore.rs` take no Rune types; `src/app.rs` takes only `TextEdit`, the
platform-neutral `FileHandle` a picker returns, and the `Tx` that `poll` receives. Keep it that
way so the logic stays testable without a window. `src/scan.rs` is the one state module that
holds Rune's `Pixels`/`Latest` glue; it has no business logic and is exercised through `State`.

## Finding Rune answers

Rune is a path dependency on the sibling checkout `../rune` (upstream `dev`, fast-forwarded
every five hours by `files\scripts\refresh-rune.ps1`). That working tree is the documentation
for the framework this app compiles against — read its source, tests and READMEs, not memory or
the website (which may describe a different HEAD). Resolve it once per shell:

```sh
R=../rune
```

The public Rune docs are useful for orientation, but they may describe a different rev; the
checkout's README, source and tests are authoritative here. Go straight to the file that answers
the question:

| Question | Read |
|---|---|
| How the framework works: lifecycle, key routing, headless flags | `$R/crates/rune/README.md` |
| A component's options and variants | `$R/crates/rune-kit/README.md`, then `$R/crates/rune-kit/src/<area>/` |
| A builder method on `El`/`Cx`/`Tx` | `rg -n "pub fn <name>" $R/crates/rune/src/el` |
| What an element does to layout or paint | `$R/crates/rune/src/el/` — `layout/`, `visuals/`, `text/`, `scroll.rs`, `anchor.rs`, `sticky.rs` |
| `Runtime`'s test API | `$R/crates/rune/src/runtime/api/*.rs` and `runtime/input/api.rs` |
| A working example of a feature | `rg -n "\.<method>\(" $R/examples` |
| CLI and headless-run flags | `$R/crates/rune/src/tooling/args.rs` |
| Frame pipeline, commits, state ownership | `$R/ARCHITECTURE.md` |
| Why a decision was made | `$R/research/` |
| What a newer rev changed | `$R/CHANGELOG.md` and `$R/changelog/` |

What makes a lookup fast:

- Grep the implementation, not prose. `rg -n "fn <name>" <crate>/src` lands on the behaviour and
  its doc comment, which is the contract ("skips exiting elements", "takes no layout width").
  README prose lags and the docs site may describe another rev.
- A builder's default is the field initializer in the same module: `rg -n "<field>: " <file>`.
- Behaviour tests are the best examples: `rg -n "<thing>" $R/crates/rune/src --glob '*_tests.rs'`
  and `$R/crates/rune/src/**/tests/`.
- For anything about **this** app's tree, stop reading source and ask the binary:
  `cargo run -- --tree /tmp/t.json --scene NAME --settle` is ground truth for keys, roles,
  labels and rects.
- `$R/scripts/app-audit .` scans this repo for startup and frame-budget pitfalls (heuristics;
  `--strict` exits 1 on a finding). Run it before claiming a perf win.
- **Never write into `~/.cargo/git/checkouts/`.** It is a Cargo cache: a rev bump deletes it. Put
  app-specific conclusions in this file's matching section and framework conclusions in
  **Learnings** with the file that proves them.

## Framework fixes

The app compiles the working tree at `../rune` (`D:\web\rune`), a normal clone of the upstream
repository — not Cargo's cache and not a rev. Treat it as source: a change there must be committed
on a branch, because the refresh job only fast-forwards and skips a dirty tree. Never edit
`~/.cargo/git/checkouts/` (a cache of a rev this app no longer uses) and never vendor a patched
Rune into this repo.

When the framework looks wrong — a bug, a missing API, or a documented behaviour the code does
not have — first bring `../rune` to the current upstream head by hand
(`git -C ../rune pull --ff-only`) and rerun the failing case; the five-hourly refresh may already
carry the fix, so check `git -C ../rune log --oneline -5` before digging in.

Only if the current upstream still reproduces it, stop and ask the user whether to change Rune.
Show the evidence (file, test, failing case) and the proposed fix, and wait for approval.
Develop an approved fix on a branch in `../rune`, or in a second clone so the shared tree stays on
`dev` and the refresh job keeps running — never in this repo.

When the local fix works, report it and discuss the upstream contribution with the user. Rune
does not take pull requests (its README says so): if the user agrees, open an issue with the
reproduction, the proposed API and the trade-offs, and give the user the link. Do not leave this
app on a fork: once the fix lands upstream the refresh brings it in and the branch can be deleted.

## Platforms

This project is cross-platform: Windows, Linux, macOS, iOS and Android are all first-class
targets. Desktop is not the default assumption.

- Design every feature for all five targets before writing it. Platform APIs sit behind a
  trait/`#[cfg(..)]` seam and the shared path compiles on every target; no target's code leaks
  into the common path.
- `src/app.rs`, `src/view.rs`, `src/ui/`, `src/model.rs`, `src/theme.rs` and the shared half of
  `src/keystore.rs` are the core: keep them free of platform types. A platform
  vault implementation is the only place a key operation names an OS API. `src/main.rs` is the
  desktop shell; the Android target loads the same library through `src/android_jni.rs`
  (`JNI_OnLoad` → Rune's host), and an iOS target gets its own entry point the same way.
- OS-specific code gets its own module with one abstraction per capability (storage, keystore,
  biometrics, camera, clipboard, file dialogs); never scatter `#[cfg(target_os)]` through the
  shared path for a future mobile feature.
- The wallet column is 390 points wide on desktop and on a tablet (centred there) and stretches
  to the window on a phone; only its height always follows the window, below the safe areas and
  the keyboard. A tablet is a window whose shortest side is at least 600 points (`is_tablet` in
  `src/view.rs`, Android's `sw600dp`), so a landscape phone keeps stretching. Assume platform
  differences — DPI/scale, fonts, path separators and case sensitivity, line endings, locale,
  clipboard, file dialogs and input (hover/right-click are not mobile gestures).
  Snapshots run at `--scale 2` for a reason; never hard-code a pixel ratio.
- `#![deny(unsafe_code)]` keeps the app free of hand-written unsafe. Business logic stays in
  pure-Rust crates; a native crate (the platform key store, TLS, Windows Hello,
  LocalAuthentication) lives behind a module and has a written reason in `Cargo.toml`. The
  documented exceptions are the Android Keystore JNI bridge (`src/android_jni.rs`),
  `src/gate/windows.rs` (the one `RoInitialize` call WinRT needs on the worker thread),
  `src/gate/apple.rs` (the objc2 LocalAuthentication calls) and `src/camera/ios.rs` (the
  AVFoundation frame delegate and pixel-buffer copy); each sets
  `#![allow(unsafe_code)]`, carries a SAFETY note, and stays off the shared path. Never lift the
  deny for the rest of the app.
- A target with no implementation yet is a gap to wire, not a reason to exclude it. Keep it
  compiling and fall back by capability (see `keystore::platform()`), never by claiming
  unwired behaviour.

## Views

- `view` is pure: no I/O, no clock reads, no randomness, no sleeps, no locks, no `println!`,
  no global mutation. It reads `State` and `cx.system_dark()` and returns elements.
- Every testable/animated element has a stable `.key("area/thing")` (never a list index), a
  `.role(..)`, a `.label(..)` or `.help(..)` (icon-only controls included) and `.focusable(true)`
  where the keyboard can reach it. `.key` is retained identity and the automation id; `.test_id`
  is a second selector that survives a key rename and is reported in `--tree` as `testId`.
- Stateful controls also declare `checked`/`expanded`/`value`; a custom widget that is only
  painted has no meaning to a reader. Container-managed widgets handle bubbled actions with
  `.on_a11y_action(..)`.
- Handlers (`.on_press`, `.on_drag`, `.on_key`) call methods on `State`; work belongs there, not
  in `view`.
- Colours, sizes and motion come from `theme::AppTheme`, `theme::kit(dark)`, `theme::metrics` and
  `ui::*` text styles; never a raw `Color`, px size or duration at a call site.
- The palette is chosen once, in `view`: `s.appearance.dark(cx.system_dark())`. A screen receives
  its `AppTheme` and never reads the system appearance itself, so Settings' System/light/dark
  choice reaches every layer, including the lock screen, the titlebar and the sheets.
- Floating layers you own (toast, sheet, scrim) are siblings of the screen attached by
  `view.rs`, not children of the scroll body; give them
  `.absolute(0.0, 0.0).w_full().h_full()`. A bare `el()` root stacks children at the origin.

## Hard rules for this app

These are app facts, not layout advice: a screen that violates one is wrong even when it looks
right.

- **This build has never shipped; never add compatibility code.** There is no supported old data:
  key records, backups, preferences, saved state and scene fixtures may change format freely.
  Replace the reader/writer, delete the old branch and its tests, and start tests from the current
  format. Do not add a migration for a format that never reached a user.

- **Single key, single signature.** Every wallet is one EOA on Polygon: one key, one address,
  one signature. There is no Safe, no owner list, no threshold, no pairing, no second signer and
  no downgrade switch. Never add a multisig mode or a "confirm on another device" step to this
  app; a user who needs that uses a dedicated multisig wallet instead.
- **The launch lock comes before every screen.** A normal launch opens on `LockState::Checking`
  and `on_ready` calls `State::begin_unlock`; no screen — not even setup — is drawn while
  `lock.stage != Unlocked`. Windows uses Windows Hello through `UserConsentVerifier`; Apple uses
  `LAContext` `DeviceOwnerAuthentication` (biometrics or the device passcode); Linux tries
  `fprintd-verify` and then `pkexec`, which is polkit's administrator/password prompt, not a
  fingerprint. Those three are blocking calls on a worker thread. Android's prompt is owned by
  the activity, so `src/gate/android.rs` reports `requests_from_ui`; `LockState` asks through
  `Tx::request_user_presence` from `tick` (the frame's `Tx` is the only route to the activity)
  and applies the answer in `apply_user_presence`. That prompt is `BiometricPrompt` on API 28+
  (with the device-credential fallback), `KeyguardManager` on 26–27, and the manifest carries
  `USE_BIOMETRIC`. A `NeedsSetup` status blocks until the user turns the method on; only
  `Unsupported` — no API level, no enrolled method, or a host that cannot show the prompt —
  offers the password path. The gate is a presence check, not a key binding, and it stops a
  person at an unlocked desktop, not code running as the user. The app-password fallback
  verifies against the vault copy; it never calls the cloud. The framework API is #4093, landed
  in `988990a`; do not add a custom `RuneActivity` subclass or a second JNI bridge for it.
- **One wallet password, one sealed row per wallet.** The password derives an Argon2id key that
  seals a random master; the master seals every wallet's key and its profile. The two secrets —
  password and API token — reach `keystore::Vault` (the system vault, or Android Keystore
  wrapping a sandbox record) only after `crate::pepper` seals them under a fixed key built from
  three constants and assembled at run time. That layer is **obfuscation, not a second factor**:
  the key ships in every build, so code running as the user can recover it. It exists so a vault
  record that leaks on its own (a keyring file copied off disk, a credential backup, a commodity
  dumper) is ciphertext instead of a working password and token, and it stops nothing else. The
  key must never change: every sealed record in every install is bound to it, and
  `pepper::tests::the_assembled_key_never_changes` pins it. There is no file fallback: a target
  without a vault returns `VaultError::Unavailable`
  and the setup gate stays shut. The setup gate **generates** the password instead of asking the
  user to invent one: 32 characters from an unambiguous alphabet, written in eight groups of four,
  shown once with a secret copy (`Tx::copy_secret`, never a plain copy) and confirmed by pasting
  it back. The user must acknowledge saving it outside the device. It is then read from the vault;
  the raw key exists only inside a `Zeroizing` buffer for one signature, QR or backup.
  An interrupted setup is resumable: `keys::bind` writes the vault copy before the master record,
  so a launch that dies in the middle leaves a password with no master, and `State::check_setup`
  finishes at the token step with that same password (`resume_setup`) instead of generating a
  replacement that could never open the master.
  `BackupForm.secret` is a `Zeroizing<String>` cleared by every route out of the screen.
  Forgetting the password is permanent: there is no reset, which is why setup requires the copy,
  the paste and the explicit acknowledgement before it will continue. The setup warning names the
  consequence: the password is the only way to decrypt the private keys, losing it makes them
  unusable, and an unbacked-up key means the funds are gone. The app never shows the saved
  password back to the screen; only the freshly generated value is drawn, on the screen that
  creates it. A second device joining an existing database selects "Use existing" and types the
  password already protecting it: `keys::bind_existing` verifies the master and must never create
  one, or every row sealed under the old master would become unreadable. Changing the password
  requires the current one (checked against the cloud master, not the vault), generates the
  replacement with the same copy/paste/acknowledge ritual, and re-seals that one record: no wallet
  key is downloaded, re-encrypted or re-uploaded, because every wallet key is sealed by the master
  and the master does not change. Backups already made keep the old password.
- **Removing a wallet asks for the wallet password.** The delete confirmation carries a secure
  password field, not just a Yes/No: the typed value is checked against the vault copy and the
  cloud row is deleted only on a match, so an unlocked window is not enough to erase a key. The
  field is zeroized and cleared on cancel, on a rejected password and on success. (`src/app/wallets.rs`,
  `src/view.rs`)
- **Generated values avoid the digit `4`.** A generated app password is drawn without it, and
  `keys::create_wallet` keeps drawing keys until the derived address contains none (`4` reads as
  death in Chinese; roughly one address in thirteen qualifies). This is a preference about what
  the app hands the user, never a property of the key: a typed password, an imported key and an
  address that already exists are never rewritten. (`src/keys.rs`)
- **The wallet list order is one saved rank per wallet, and nothing else.** `Wallet::order`
  is an ascending position sealed into the profile like the name; a drag rewrites the ranks of
  the rows it shifts, and the row's move-to-top button is the same change with no pinned flag
  and no pin time. Dragging and that button appear only after the search box's edit button puts
  the list in its reorder mode; browsing stays a plain, tappable list. There is no separate
  order table, no pin state and no cross-device order log. `State::sort_wallets` keeps the
  vector sorted by rank then address, so a row that predates ranks (rank `0`) still has a
  stable place. A filtered list is not draggable:
  a drop among hidden rows would be a move the user cannot see. (`src/app/list.rs`,
  `src/ui/list.rs`, `src/store.rs`)

- **The wallet list reads balances for the cards on screen, four per request.** Each card
  reports through `El::on_visible`; `State::refresh_visible_cards` turns those reports into one
  JSON-RPC batch of up to four addresses (two `eth_call`s each) on a worker thread, three in
  flight at most. A card below the fold is not read until it is scrolled to, and a report only
  becomes a request once the scroll has rested for 0.2 s, so a fling reads the screen it stops on
  instead of every card it crosses. The card draws USDT and USDC only, so that is all the list
  reads: POL comes from the wallet's own `snapshot` when it is opened. Coming back to the list
  inside the 20 s freshness window reads nothing again, so flipping to Settings and back is not
  a request per flip, and a card that simply stays on screen is read again once a minute. A list
  refresh never writes the profile back to D1: that path costs an Argon2id and two D1 round trips
  per wallet, for numbers the next launch re-reads anyway. (`src/app/sync.rs`,
  `src/chain/live.rs`, `src/ui/list/card.rs`)
- **The QR is the raw key; the backup is a standard keystore.** Once the vault has opened the row,
  the QR contains `0x` + 64 hex and any EVM wallet can import it, so the screen must warn that
  anyone who sees it controls the wallet. The file path writes a standard Ethereum keystore v3 JSON
  (PBKDF2-HMAC-SHA256 + AES-128-CTR + Keccak MAC) encrypted with the same app password, so
  MetaMask/Geth and similar wallets can import it. A private key must never reach a file,
  application directory, environment variable, plaintext `Debug`, log or network payload by any
  other path. Both methods ask the platform `SystemGate` again before their page opens — the QR
  page and the file form — because each one hands out a copy of the key; a cancelled or refused
  unlock keeps the options page up with an error, and only a target whose gate is `Unsupported`
  (already gated by the app password at launch) goes straight through. The QR page reads the key
  on that same answer and paints the code: there is no second "unlock and show" step to press.
  (`src/app/backup.rs` → `request_backup_access`, `enter_backup_stage`)
- **A scanned QR fills one recipient, from a known encoding only.** The Send form's scanner
  accepts a plain `0x` address, an EIP-681 native payment (`ethereum:0x…@137?value=…`) and an
  EIP-681 ERC-20 transfer, where the recipient is the `address=` query value and never the token
  contract in front of `/transfer`. Any other scheme or payload fails closed on the scan screen;
  the QR text is untrusted and never becomes an amount, key or network. The image picker is
  `Tx::pick_file`, so it works on desktop, Android SAF and iOS; live capture is nokhwa on
  Linux/Windows/macOS and AVFoundation on iOS, while Android's Rune host has no camera API and
  shows the image path instead. `src/qr.rs` decodes, `src/camera/` captures and `src/scan.rs`
  owns the session; a headless scene never opens a device. (`src/qr.rs`, `src/scan.rs`)
- **The cloud is the only wallet store, and this client is the only client.** Wallet rows live in
  Cloudflare D1 and are reached with `src/remote.rs`: one statement per request, no Worker and no
  relay. The API token is the account's D1 credential — it can read, rewrite and delete every row
  — so it lives in the vault and nowhere else, and only the envelope in `src/seal.rs` keeps the
  keys unreadable to it. Consequences that are part of the design, not bugs:
  - A write that loses a race must lose loudly: every upsert carries a revision guard. Never
    replace it with a read-modify-write.
  - D1 has no cross-request transaction, so one wallet is exactly one row and one statement.
  - D1 Time Travel keeps deleted rows for about 30 days, so "removed" means "removed from this
    app", never "gone from Cloudflare". The copy must not claim the cloud keeps no copy.
  - There is no local wallet list, relay or hidden server to fall back to: a launch without the
    cloud shows the error banner and a Retry.
  - Every D1 route carries the account id, so the first connection needs one. `remote::account_for`
    asks Cloudflare for the token's accounts and accepts the answer only when it is exactly one;
    a token that may not list accounts (`RemoteError::Account`) opens the setup screen's account
    field instead. Never guess between accounts and never drop the id from a request path.
  The backup file is still written to local disk and the user decides where it goes; there is
  still no in-app restore page (importing the keystore is future work) and no key escrow.
- **One signing path, one broadcast.** compose → review → system unlock → vault-opened
  signature → broadcast → sent → receipt, in that order. A worker thread (`run_send` in
  `src/app/send/worker.rs`) performs the key and network calls and reports through a channel; `tick`
  applies the result. The sign button disappears the moment signing starts. A transfer asks the
  platform `SystemGate` again before it opens the key — the launch lock can be hours old and an
  unlocked window alone must not spend — so `SignPhase::Authorizing` comes first, and a refusal
  is `SendFailure::Auth` with nothing signed. A gate whose prompt is owned by the activity
  (Android, `requests_from_ui`) shows it from `drain_send` *before* the worker starts, and the
  worker then signs without asking again (`SendJob::authorize` is false). A target whose gate is
  `Unsupported` was already gated by the app password at launch and proceeds without inventing
  a prompt.
  Never render "signed", "broadcast", "sent" or "confirmed" before the chain says so:
  `SendStage::Sent` carries the real broadcast hash, and
  the confirmation line reflects the receipt (`None` = waiting, `Some(true)` = confirmed,
  `Some(false)` = reverted). A failure before broadcast returns as Try again.
- **Polygon mainnet only.** `Network::chain_id()` is 137, with no testnet, no network switch and
  no second set of chain config. The chain pill (`badge/network`) is read-only information.
- **The desktop window cannot maximize.** Its only titlebar is the app's own band
  (`ui::titlebar`): the band drags the window and carries Minimize and Close, never Maximize;
  `State::tick` restores the window if a titlebar double click gets it maximized. The phone
  stays 390 × 844 below the band (`fit_content_height` sizes the window to band + phone).
- **One window per user.** The app owns one window. If a second launch is wired, claim
  `rune::single_instance(..)` before `run()` and skip it under `rune::is_headless()` so
  snapshots still run beside a live window; never add a second independent window to this shell.
- **Every wallet is one EOA on mainnet.** Home and the list read that one address and balance;
  inline rename and removal live on the wallet detail page. There is no wallet-settings page and
  no per-network record.
- **Amounts are `u128` base units end to end.** Format at the edge with
  `model::format_amount(raw, decimals, max_frac)` and parse with `model::parse_amount`; never
  carry a `f64` through state or a balance comparison. Both use the active locale's separators
  (`model::number_style`): a decimal comma in ru/es/pt and Indian grouping in hi; the `_in`
  variants take an explicit style so tests stay locale-independent. Fees come from
  `chain::Fees` in base units; a failed refresh keeps the last known fee market rather than
  inventing a price.
- **Networks are values, not strings.** `Network::chain_id()` and `explorer_tx()`;
  never write an RPC or explorer URL inside a screen.
- **Keep the seams.** Do not scatter `if is_demo` through the UI: scenes build a neutral
  in-memory placeholder in `src/scenes/`, `src/store.rs` is the public record, `src/chain.rs`
  is the only network path, `src/keystore.rs` is the only key store, and `src/backup.rs` is the
  only backup format. A real backend replaces a `Vault` implementation or one function, never a
  screen.
- **Only wired capabilities are claimed.** A target or target-specific feature is described by
  what its code path actually does. `keystore::platform() == None` means no key storage exists;
  never advertise biometrics, a platform store, background sync or a backup target that has no
  module and no call path.
- **Every screen has a scene** (`SCENES` in `src/scenes/mod.rs`) that needs no key, no network and no
  clock; `every_screen_has_a_scene_that_renders` is the floor, not the goal.

## Localisation

- Every user-facing string goes through `t!("key")`, `tn!("plural.key", n)` or
  `i18n::tf(key, &[("name", value)])`; no literal English in `ui/`, `view.rs`, `app.rs` or
  `model.rs`. Keys built at runtime (`Network::name_key`, `SendFailure::body_key`, …) are covered
  by `every_key_the_model_builds_is_translated` in `src/model.rs`.
- English (`locales/app/en.json`) is the source and the fallback: add the key there first, then
  to every other catalog. `build.rs` fails the build if a locale misses a key or has a different
  set of `{{placeholders}}`; the translation-key test in `src/tests/keys.rs` proves the **code**
  and the catalogs agree (a `t!` naming a missing key, a placeholder that would reach the
  screen). `cargo test` runs both.
- The locale is process-wide (`CURRENT`, an `AtomicUsize` in `src/i18n.rs`). Only
  `State::set_locale` and tests may switch it; every locale-sensitive test takes
  `i18n::test_guard()` first, or parallel tests interleave labels. Restore English at the end of
  a test that iterates locales.
- Plurals use the CLDR categories the catalogs ship: `.one/.other` for en/es/pt/hi, `.other` for
  zh/ja/ko, and `.one/.few/.many/.other` for ru. `i18n::plural` decides; never format "N items"
  by hand.
- Counts go through `tn!` (or `i18n::tn`), and relative times through `model::relative_time`
  (`time.minutes`/`time.hours`/`time.days`). Never `to_string()` a count into a sentence, and never
  hand-build an "ago" string in a view: `tick` decides the bucket, the view formats it.
- Keep one register and one glossary per language. A new or changed term is updated in all nine
  catalogs in the same change, not only in the string being edited.
- Adding a language: copy `en.json` to `locales/app/<tag>.json`, translate every key, add the tag
  and its `NATIVE_NAMES` entry in `src/i18n.rs`, add `(tag, CONST)` to `LOCALES` in `build.rs`,
  then run `cargo test` (the translation-key test is part of it).

## rune-kit

- `TextInput::new(&s.field)` copies the `TextEdit`; `.on_edit(|s: &mut S| &mut s.field)` supplies
  the write path. A view only has `&S`, so `ui::input` takes the `&TextEdit` **and** the write
  closure. Call `.key(..)` on the element `build(&k)` returns, or the field is untappable.
- `TextInput::label` / `TextArea::label` are accessibility-only and draw nothing; both default to
  280 pt. For a visible label wrap the built control in
  `Field::new().label(..).control(..).build(&k)` and give the input `.width(None)` so it fills
  the field; keep `.label(..)` on the inner control for accessibility. A field that carries a
  secret sets `.secure()` (the app's `ui::input(.., secure = true)` does), never a plain field
  with a masked placeholder. This app has no password field; a key must never become one.
- `SegmentedControl::new(&labels, selected)` is 232 pt wide by default and truncates longer labels;
  use `.fit()` (segments as wide as the widest label) or `.width(Some(w)/None)`.
- `t!` is a macro and `i18n::t` is a function: a theme parameter named `t` shadows the function
  inside that body, so use the macro there (or `i18n::t(..)`) and never import both names in one
  module (`E0252`).
- `Shape::new().stroke(points, width, color)` is the 3-argument open polyline with round caps;
  `stroke_with(points, closed, width, cap, color)` is the 5-argument form used by `ui::icons`.
  A chained `.stroke(pts, w, LineCap::Round, color)` is the wrong arity — the usual cause when a
  hand-drawn icon looks like a tick.
- A card that stacks children is a `col()`; a `row()` of grown cards needs `.items_start()` and
  `.min_w(0.0)` on each card, or flex sizing lets them overlap.
- Overlay builders (sheets, menus) collect into a `&mut layer` at the root: `view.rs` creates the
  `Vec`, screens append, and the layer is attached after the screen. Kit overlay builders
  (`Menu`, `Select`) take `.build(&k, &mut layer)` and return their trigger. A dialog that is only
  a child of the scroll body scrolls away with it.
- Build controls from `theme::kit(dark)` (a `Kit::from_palette`); don't hand-roll control colours
  that the kit already draws. The app's own controls in `ui/kit/` are the deliberate exception: they
  read `AppTheme`, because the 390-point column's 52/46-point actions and 18-point cards are not the
  kit's desktop metrics. A new control joins `ui/kit` rather than becoming a `rune_kit::Button`; a
  component whose hard part is a state machine (`TextInput`, `SortableList`, `Slider`,
  `SegmentedControl`, `Switch`) comes from `rune-kit` directly. A `Color` comes from
  `rune::color::hex("#rrggbb")`, `oklch(..)` or an `AppTheme` field; there is no `from_rgb8`.
- `Runtime` does not call the app's `poll`; tests attach it (`rt.poll = Some(poll)`). Direct
  `rt.state` writes need `rt.invalidate()` before the next frame.

## Fonts and text

- This app does not set `AppSpec::fonts`: Rune's built-in faces are used and nothing is embedded.
  They are the font contract; never hard-code a family or assume a system font has the glyph.
  If a script needs its own face, remember `AppSpec::fonts` **replaces** the built-in list
  rather than appending to it — ship every face the UI needs in that one slice, and register the
  script's fallback (`App::script_fallback` / `Tx::set_script_fallback`) where the automatic
  fallback does not apply.
- Sizes and weights only from `src/ui/kit/typography.rs` (`DISPLAY`, `TITLE`, `HEADING`, `BODY`, `BODY_LH`,
  `LABEL`, `CAPTION`, `CAPTION_LH`, `MICRO`, `MONO`); no raw size/weight at call sites. Body copy
  that may wrap uses `BODY_LH`/`CAPTION_LH`, not the tight siblings.
- Addresses, hashes and amounts use `MONO`, and long ones need `.wrap_anywhere()` (see Layout).
- Nine catalogs include Chinese, Japanese, Korean and Hindi: a new text style or window size must
  keep those scenes legible (`--scene zh-cn`, `--scene ru`, `--scene hi`), not just English.
- A Devanagari danda (`।`) that directly follows a Latin word renders as a broken vertical block:
  the run is shaped by the Latin face. End the sentence on a Devanagari word (or use `.`); keep
  the danda next to Devanagari text, where the fallback picks the Devanagari face.

## State

- One `State` in `src/app.rs`, one enum per mode; no clusters of `bool`/`Option`/`Instant`.
  `Screen`, `Menu`, `CreateStep`, `SendStage` and `SignPhase` are the machine; `CreateStep`
  advances through `State::create_next()`, not ad-hoc flags.
- `State::tick(clock, tx)` is `AppSpec::poll`. It returns `true` **only** when something visible
  changed, so an idle window draws nothing. It owns the toast expiry, the signing phases
  (0.75 s / 0.85 s) and the minute that ages "3 minutes ago".
- Timers use `tx.wake_at(..)`; handle the wake in `tick`. No `sleep`, no background thread that
  mutates state directly.
- Wallet profiles and preferences are written by one lazily started worker in send order, so a
  refresh that lands after a rename cannot restore the old name in the cloud. The worker
  re-derives the master and seals the profile itself, so a plaintext name never leaves the
  process. An action whose toast reports the save waits for its acknowledgement; a cache write
  queued from `tick` never makes a frame wait for Cloudflare. Every scene fixture sets
  `State::is_scene`, which makes those writes no-ops: `--scene` runs in a normal window, and its
  placeholder must never overwrite real rows or settings.
- `now_ms()` is refreshed by `tick` once a second; `view` uses `s.now`, never the clock.
- Startup work belongs in `State::default` (locale and the vault check, which decides whether
  the setup gate is drawn) or `on_ready` (the first cloud read, skipped by headless scene runs),
  never in `view`. The key vault and Polygon are touched only from handlers or worker threads,
  never during a frame. An update that is not frame 1's state lands with
  `Tx::instant()`.
- `poll` runs before input and again after every non-`live_only` handler, alternating with input
  it queues, up to four follow-up rounds; a handler's write is visible in the same frame. A
  `live_only` handler runs no follow-up poll: if the view reads what it changed, call
  `Tx::request_poll()`.
- Off-thread work lands through `Latest<T>`, `rune::task::spawn` / `task::serve` or `machine`,
  then a wake read in `poll`; high-frequency values use `Live<T>` with `Tx::live_only()`. Never
  hold a lock in `view`, never mutate `State` from another thread, and never let a stale answer
  overwrite a newer one.

## Layout

- The desktop window is fixed at 390 × 844 (`.centered()`, `resizable: false`, and a
  `min_size` pinned to the band + phone, because Rune's default 420-point minimum otherwise
  widens it). On mobile the window is the screen: a phone's column is the window in both
  orientations, a tablet's is 390 points wide and centred. There is no third breakpoint: every
  screen is one fluid column.
- The header height comes from `theme::metrics`; the bottom menu reads `State::layout`; don't
  restate `48.0`/`72.0` at a call site.
- **Spacing is one step: `theme::metrics::PAD` (12 pt).** Every gap, padding, inset and
  spacing spacer uses it, so screens line up on one grid; don't put a raw `12.0` (or any other
  spacing number) at a call site. A deliberate adjacency stays `.gap(0.0)`.
- Rune is Taffy flex/grid with `flex-shrink: 0` and `border-box` defaults. Borders paint inside
  the box and take no layout width; `.border_layout()` opts into a device-pixel-snapped border
  that does, so a padding calculation that adds the border is off by it.
- **Text never wraps unless asked.** A sentence/paragraph needs `.w_full().wrap()`; an unbroken
  string (address, hash, id) needs `.w_full().wrap_anywhere()`; a one-line row/label needs
  `.truncate()` or `.max_lines(n)`. A wrapping child of a `row()` also needs `.min_w(0.0)` or
  `.shrink()`: flex `min-width:auto` otherwise keeps it at max-content width and it overflows
  with no error and no ellipsis. Before rendering, list the suspects —
  `grep -rn "text(" src/ui | grep "w_full()" | grep -v "wrap\|truncate"` — then look at the
  snapshots anyway: a clipped sentence passes `cargo check` and every test.
  `.truncate_middle()` (keeps both ends), `.truncate_head()` (keeps the end) and
  `.truncate_fade()` pair with `.truncate()`; all four set `flex-shrink: 1` and zero an automatic
  `min-width`. A full address that must stay complete uses `.wrap_anywhere()`; a one-line row
  uses `.truncate_middle()`, never a truncation that hides the middle by accident.
- Scroll range is measured from the viewport's first child; the viewport's own `.pb(..)` is
  **not** counted. Put bottom padding on the content column inside the scroll (see `ui::body`),
  or the last card stops flush with the viewport edge and kisses the bottom menu. Raising the
  menu does not help: both edges move together. `El::scroll_margin` only affects
  `Tx::scroll_into_view`, not the scrolled-to-bottom rest position.
- Read sizes with `cx.layout_size(key)` / `cx.layout_with(key, ..)`, not whole rects. `.grow`
  inside an auto-height column collapses a `.scroll` to 0 — bound the ancestor height and add
  `.min_h(0.0)` on intermediate columns.
- Builder names are not CSS names: `.px/.py/.pt/.pb` (no `.padding_top`), `.shadow(y, blur,
  color)` (3 args), `.radius(r)` only (no per-corner radius), `.align(Align::Center)` for text
  (there is no `.center_text`, `.line_height` or `.align_start`; line height lives on
  `TextStyle::lh`).
- Popovers and sheets use `.anchored*` / the layer pattern, not ad-hoc `.absolute` offsets.
  `.anchored_fit(..)` clamps both axes so a long menu scrolls; the viewport inside must
  `.shrink()` with `.min_h(0.0)` on it and on the columns around it, or the list still runs off
  the window.
- `.sticky_top/.sticky_bottom/.sticky_left` pin during paint and hit testing without re-laying
  out; a sticky header takes its inset from the scroll position, not a second copy in the body.
- Long lists use `El::virtual_rows`, stable subtrees use `memo`.

## Motion

- Springs only: `.motion(..)`, `El::transition_motion`, `El::frame_motion`, `El::press_motion`,
  `Transition`. No hand-stepped animation loops.
- Frame 1 never animates; entrances start on the first commit. `Tx::instant()` lands an update
  without motion, and a geometry test calls `frame(dt)` or `settle_all()` before reading rects.
- Reduce Motion is automatic; don't special-case it, and never encode a duration the user
  cannot turn off.

## Performance

- Idle = zero work: no always-on frame loop, no unconditional `poll` returning `true`.
- No file I/O / `stat` / `sync` / rename in `view`, `poll`, input or animation.
- Every cache bounded in entries and bytes (count decoded pixels; the receive QR shape cache is
  keyed by size and scale).
- Run the pinned checkout's `scripts/app-audit .` before claiming a perf win; `--strict` exits 1
  on a finding. It is a heuristic, not a substitute for a flushed frame budget.
- Work that is not visible on frame 1 belongs in `on_ready` (or `State::default` for cheap locale
  detection) and lands with `Tx::instant()`; no network, disk or indexing in `view`/`poll`.
- The wallet list's once-a-minute card read is the one timer-driven chain read: `poll` arms a
  wake and starts a worker, so the frame never waits, and a pass that changes no number draws
  nothing.
- Reuse `El::virtual_rows` and `memo` instead of rebuilding a long list or a stable subtree; an
  idle window must not rebuild the tree just because `poll` ran.

## Accessibility

`.label(..)` (or `.help(..)`) on icon-only controls, `.role(..)` on custom widgets,
`.checked`/`.expanded`, `.focusable(true)`, and a keyboard path for every pointer action. A
canvas icon inside a labelled control is `.a11y_hidden().role("presentation")`, so the control is
what a reader announces.

Accessibility is built from the tree, not from wrappers: unlabelled layout wrappers are omitted,
so an icon-only control needs `.label(..)` or `.help(..)`. A test can read
`Runtime::accessibility_json()` or fire `Runtime::accessibility_action(..)`; a custom widget
handles bubbled assistive actions with `.on_a11y_action(..)`. Text-input values are not exposed as
accessibility names; a visible label is a real `Field` label, not a placeholder colour.

## Tests

- `Runtime` drives frames, pointer, keys, IME and a11y without a window:
  `Runtime::new(state, view::view, (PHONE_W, PHONE_H), Env { system_dark, scale })`. The helpers
  in `src/tests/testkit.rs` are the pattern: `rt()` sets `rt.poll = Some(poll)`, frames and
  `settle_all()`; `settle()` invalidates after a direct `rt.state` write; `tap()` settles before
  `find`; `advance()` steps 1/60 s frames.
- One test per behaviour: input → state change → presented geometry. Assert on keys
  (`rt.presented(key)` returns `([x, y, w, h], opacity)`), not on prose.
- `rt.find` returns the layout position while the pointer picks the presented one, so
  `settle_all()` first (especially during an enter transition). A `--tree` key lookup ignores
  exiting elements; use `rt.presented(key)` to watch an exit.
- `rt.paste("...")` focuses nothing and lands on the next frame: tap the field key, paste, then
  step a frame before reading the `TextEdit`.
- `rt.elements()` is flat and keyed; there is no `rt.tree()`. Read the test surface in
  `$R/crates/rune/src/runtime/api/` (`frame`, `elements`, `a11y`, `update`) and
  `runtime/input/api.rs` before assuming a helper.
- `rt.set_viewport((w, h), scale)` resizes without rebuilding: a scale or viewport assertion is
  a second frame, not a second runtime. Keep the `--scale 2` snapshot in mind when asserting pixels.
- Guard any process-wide global (cache, session) with a `Mutex`; parallel tests share it.
- The test build keeps the cloud store in memory (`remote::memory`) and the vault in memory, so a
  test can never reach the developer's real database or keyring. `keys::bind` installs the test
  password and `install_key` writes one sealed row; a test that signs must do both.
- Locale is process-wide: take `i18n::test_guard()` in every test that reads or writes it, and
  restore English when the test ends.
- `every_screen_has_a_scene_that_renders` requires every `SCENES` entry to render; add a scene
  for each new screen and each new visible sub-state, then **look** at its snapshot. Crop and
  scan for text reaching or crossing the right edge; unwrapped text passes `cargo check` and
  tests.
- Step frames; never `sleep`. `./dev.sh --check` is the handoff gate.
- Testing must not leave junk behind: delete any files it produced that you don't need
  (snapshots, strips, `--tree` dumps, logs, scratch dirs) before you finish.

## Learnings

Rune is newly released: docs lag, APIs shift. When something costs real research to figure out
(a misdocumented API, surprising behaviour, a pattern that finally works), write the conclusion
down **in the same session**. App-specific rules go in the section they belong to; framework facts
that do not go here, one line naming the file that proves them. Never write into
`~/.cargo/git/checkouts/` (a Cargo cache; a rev bump deletes it); a framework fix follows
**Framework fixes**. If a skill / workflow doc for Rune exists, update it too.
Checked against `../rune` @ `094e8a1e` (2026-12-10). The tree follows upstream `dev` and is
fast-forwarded every five hours, so re-verify these facts against the current head — one outlives
a single rev only if it still matches that tree.

- **`on_press` took over the `_tx` handlers, and `WindowOptions` is no longer a struct literal.**
  `El::on_press_tx` and `on_press_tx_any` are gone: `on_press` takes any `IntoPressHandler`, so a
  `|s: &mut S, tx: &mut Tx|` closure goes in unchanged. A state-independent closure must be wrapped
  in `TxHandler::any(|tx: &mut Tx| ..)` — a bare `|tx|` binds `S = Tx` and panics on the downcast.
  `WindowOptions` is `#[non_exhaustive]`, so `WindowOptions { .., ..Default::default() }` is E0639;
  build it with `WindowOptions::default().min_size(..).resizable(false)`.
  (`crates/rune/src/el/handlers/into_press.rs`, `crates/rune/src/window/spec/options.rs`)
- **A row this device broadcast is settled by `eth_getTransactionReceipt`, never by the explorer.**
  A native POL transfer has no RPC-log fallback, so when Blockscout cannot answer, POL activity
  can only come from the row inserted at broadcast; a receipt check started at broadcast, on
  refresh and when its detail dialog opens is what moves it to confirmed. Blockscout's public API
  answered `403` with a Cloudflare challenge on 2026-12-07, which is exactly the case this path
  covers. (`src/app/send.rs` → `start_receipt_check`, `src/chain.rs` → `recent_token_activity`)
- **The D1 REST API takes one statement per request and has no cross-request transaction.**
  `POST /accounts/{account}/d1/database/{db}/query` with `{"sql": "...", "params": [...]}`;
  `params` are JSON scalars, so a sealed record travels as hex. `meta.changes` is how a guarded
  upsert reports that it lost. (`src/remote.rs`)
- **`UserConsentVerifier` is a WinRT class and both calls block.** A worker thread must call
  `RoInitialize(RO_INIT_MULTITHREADED)` first; `CheckAvailabilityAsync` and
  `RequestVerificationAsync` are joined off the UI thread. `Available` means a Hello method
  (including PIN) is enrolled; `NotConfiguredForUser` is the forced-setup case.
  (`src/gate/windows.rs`)
- **A desktop app must own the Windows Hello prompt to a window.** `UserConsentVerifier`'s
  `RequestVerificationAsync` is the UWP form and takes no window, so Windows shows the prompt as
  an unowned top-level window at the default position — the top-left of the primary monitor, not
  centered on the app. Desktop apps are documented to use
  `IUserConsentVerifierInterop::RequestVerificationForWindowAsync(hwnd, message)` instead: the
  owning window centers the prompt on it, makes it modal and brings the app forward. Rune exposes
  no native handle, so `src/gate/windows.rs` takes the first visible, unowned top-level window of
  the process through `EnumWindows` (this app owns one window) and falls back to the UWP call when
  it finds none. The interop factory is reached with `RoGetActivationFactory` on the same runtime
  class name, and the returned `windows_future::IAsyncOperation` is joined on the worker thread.
  (`src/gate/windows.rs`)
- **`pkexec` is not biometric.** It authenticates through polkit, which on a default desktop asks
  for the administrator password; `fprintd-verify` is the fingerprint path and is tried first.
  (`src/gate/linux.rs`)
- **Android user presence is a callback, not a blocking call.** `Tx::request_user_presence(
  UserPresenceOptions, on_answer)` delivers `UserPresenceResult` later (`BiometricPrompt` on API 28+
  with the device-credential fallback, `KeyguardManager` on 26–27, `UserPresenceError::Unavailable` on
  desktop, iOS and web), and a headless test drives it through `Runtime::resolve_user_presence`.
  The app cannot call it from a worker, so the lock and the send flow request it from `tick`
  (the frame's `Tx`) and apply the answer in `apply_user_presence` / `apply_send_presence`;
  the worker never opens a second prompt on that target. Landed in `988990a` (#4093).
  (`crates/rune/src/user_presence.rs`, `src/gate/android.rs`)
- **`LAContext.evaluatePolicy` answers on a private queue.** Keep the context alive, send the
  reply through a channel, and block the worker with a timeout. `DeviceOwnerAuthentication`
  includes the device passcode, so a disabled-biometrics device still has a system gate.
  (`src/gate/apple.rs`)
- **A build script must read `CARGO_MANIFEST_DIR` at run time.** `env!` bakes the compile-time
  path into the cached build-script binary; after a worktree is deleted, every later build in the
  shared target dir fails on the missing locale path. (`build.rs`)
- **A guarded master write must check `meta.changes`.** Re-sealing the master is one row; if
  its revision guard loses to another device the row keeps the old master, and saving the new
  password in the vault anyway would lock the user out of every wallet. (`src/remote.rs`)
- **`GET /accounts` lists only the accounts a token's policies cover, and a token scoped to D1
  alone may get an empty list.** That is why the account id is discovered when possible and asked
  for once otherwise. (`src/remote.rs`)
- **A Cloudflare API token with D1 Edit is account-level database admin.** Scope it to the one
  database and nothing else; anyone holding it can read, rewrite or delete every row. That is the
  accepted trade of the no-worker design, and it is why the token never leaves the vault.
- **D1 Time Travel restores a database to any minute in the last 30 days**, so a deleted row is
  not gone from Cloudflare. Say "removed", not "unrecoverable". (`developers.cloudflare.com` →
  D1 → Time Travel)
- **A wake armed with `Tx::wake_at` survives the poll that set it.** Deadlines live in a sorted,
  deduplicated `Vec<f64>` that is drained only when the clock reaches one, so a later poll that
  arms nothing does not lose a future timer; re-arming the same deadline is a no-op.
  (`crates/rune/src/runtime/motion/timer_wake.rs` → `insert_unkeyed_wake`, `drain`)
- **`poll` runs before input and again after every non-`live_only` handler** (alternating with any
  input it queues, up to four follow-up rounds), so a handler's write is in the same frame's view.
  A `live_only` handler runs no follow-up poll; call `Tx::request_poll()` if the view reads the
  change. (`crates/rune/src/runtime.rs`, `crates/rune/src/el/tx.rs`)
- **`Tx::copy_secret(text, hold)` is the copy for a generated secret.** It marks the write as
  secret where the platform can (Windows clipboard-history flags, the macOS/iOS local-only
  pasteboard with an expiry, Linux `x-kde-passwordManagerHint`, Android's sensitive flag), clears
  it after `hold` if the clipboard still holds it, and returns a `SecretCopy` handle;
  `Tx::clear_secret_clipboard()` wipes it on lock or close. A plain `Tx::copy` leaves the value in
  history and sync. (`crates/rune/src/clipboard/tx.rs`, `crates/rune/src/clipboard/windows.rs`)
- **Scaling does not clip.** `El::live_scale` paints past the element's box; clip the unscaled
  parent with `.clip_soft(r)` or `.clip_rounded(r)`. (`crates/rune/src/el.rs`,
  `crates/rune/src/el/visuals/paint.rs`)
- **A non-resizable Rune window still opens at the default 420-point minimum width.**
  `WindowOptions::min_size: None` falls back to `DEFAULT_MIN_SIZE = (420, 400)`, and
  `App::fit_content_height` only drops the minimum *height*. A 390-point phone therefore came up
  420 points wide: harmless while the column filled the window, but it left 15-point margins once
  the column was pinned to 390. Pin `min_size` to the app's one size. Headless `--snap` ignores
  it (that fit lives in the native window host) and mobile ignores window options.
  (`crates/rune/src/window/spec/options.rs` → `DEFAULT_MIN_SIZE`, `size_limits`,
  `fit_min_size`)
- **Key routing has a fixed 13-step order.** A focused field with `on_submit` claims `Return`
  before `default_button()`, `Escape` closes the topmost `on_escape` surface unless a modal is
  above it, and `key_layer`/`on_key_preview` see a key before the focused control. Read
  "Key routing" in `crates/rune/README.md` before adding a handler to a sheet.
  (`crates/rune/README.md`)
- **`El::on_visible` is an IntersectionObserver, not a scroll callback.** It reports `true` when
  half the element shows in the window or its scroll viewport and `false` when it leaves, only
  on threshold crossings — and an element that unmounts never reports `false`, so a report set
  kept for later has to be pruned against what the view draws. A handler that only records a
  set pairs `tx.live_only()` with `tx.request_poll()` and costs no frame.
  (`crates/rune/src/el/layout_watch.rs`, `crates/rune/src/runtime/any_handlers_tests.rs`)
- **`El::test_id` is a second selector.** `.key` is retained identity; `test_id` is the automation
  id on `ElementInfo` (and the web DOM), so a test can survive a key rename. (`el/a11y.rs`)
- **Accessibility is built from the tree, not from wrappers.** Unlabelled layout wrappers are
  omitted, an icon-only control needs `.label(..)` or `.help(..)`, and a test can read
  `Runtime::accessibility_json()` or fire `accessibility_action(..)`. (`el/a11y.rs`,
  `runtime/api/a11y.rs`)
- **Borders take no layout width** unless `.border_layout()`; they paint inside the box.
  (`crates/rune/README.md` → Layout rules, `el/visuals/paint.rs`)
- **Native file dialogs need Rune's opt-in `native-file-dialog` feature and answer on a later
  frame.** `Tx::save_file(options, on_answer)` delivers `Ok(Some(path))`, `Ok(None)` on cancel or
  an error; ask after validation, fence the answer against a screen or wallet that moved on, and
  treat the feature as desktop-only (mobile hosts have no path picker in this app).
  (`crates/rune/src/file_dialog.rs`)
- **Android needs an explicit `JNI_OnLoad` when the app also wants the `Application` context.**
  `rune::android_main!` exports the host's loader, but a credential store that reads
  `ndk-context` must install the `Application` first; `src/android_jni.rs` does that and then
  calls `rune::__android::jni_on_load(vm, start)` itself. Android Keystore cannot hold
  secp256k1 keys, so the vault stores a Keystore-wrapped AES ciphertext, not a raw key.
  (`ANDROID.md`, `crates/rune/src/platform/android/host.rs`, `android-native-keyring-store`)
- **An eager `SortableList` has no scroll viewport unless asked.** `ScrollConfig::Auto` enables
  the built-in viewport only for virtual lists; an eager list without `.scrollable(true)` lays
  its rows past its box and never scrolls. Asking for it also gives drags the viewport they need
  for edge auto-scroll. (`crates/rune-kit/src/sortable/list.rs` → `resolve_scroll`)
- **Rune draws SVG icons from a static `Icon`, and a body with no colours of its own is a mask.**
  `rune::Icon::svg(name, "<svg viewBox=…>…</svg>")` is `const`, so brand artwork can live in the
  source; `rune::icon(&ICON, size)` sizes it and `El::color(..)` tints the mask. A body that
  names fills is rasterized multi-colour by resvg instead, and `.color(..)` then only reaches
  `currentColor` parts. Source artwork pads its glyph differently per file, so size each mark for
  a common optical weight rather than handing every one the same size.
  (`crates/rune-text/src/icon.rs`, `crates/rune-text/src/icon/color.rs`)

- **A headless scene must not follow the wall clock.** `scenes::SCENE_NOW` seeds `State::now`
  and `State::tick` keeps `now` unchanged while `is_scene` is set; without that, the tx detail
  prints the capture date and two captures of the same scene can never be byte-identical.
  (`src/scenes/mod.rs`, `src/app/tick.rs`)
- **`impl State` can be split across feature files.** A child module of `app` can define an
  inherent impl and reach the parent's private fields; methods called from `app::tick` or a
  sibling feature must be `pub(super)`. `app.rs` keeps `State`/`Default` and re-exports the
  moved public types, so `crate::app::X` paths and every caller stay unchanged.
  (`src/app/`)
- **A private UI kit plus one public re-export layer keeps call sites stable.** `ui/mod.rs` is
  the only public path; `mod kit; mod chrome; pub use ...` means `ui::primary` is one item even
  though its body lives in `ui/kit/controls.rs`. (`src/ui/mod.rs`, `src/ui/kit/mod.rs`)

- **`avdmanager create avd -k` wants the full package path.** The value is
  `system-images;<api>;<tag>;<abi>`, not `<api>;<tag>;<abi>`; the short form fails with
  "Package path is not valid. Valid system image paths are: ..." even though the image is
  installed. (`scripts/android-emulator.ps1` → `Ensure-Avd`)
- **On Windows, `bash` on PATH is usually WSL, and its paths do not exist for the SDK tools.**
  The Android build must run under Git Bash (`%ProgramFiles%\Git\bin\bash.exe`, found from
  `git.exe`), never the `WindowsApps` `bash.exe`; `android.sh` in turn needs the Windows
  NDK prebuilt (`windows-x86_64`, `*-clang.cmd`) and the suffixed build-tools
  (`aapt2.exe`, `d8.bat`, `apksigner.bat`). (`android.sh`, `scripts/android-emulator.cmd`)
- **Windows PowerShell 5.1 reads a .ps1 as ANSI unless it starts with a UTF-8 BOM.** A script
  with Chinese help text and no BOM prints mojibake; `android-emulator.ps1` keeps its console
  output ASCII and carries a BOM for the help lines. (`scripts/android-emulator.ps1`)

## Pins

- `rune`, `rune-kit` and every `[patch.crates-io]` entry are path dependencies on the sibling
  checkout `../rune` (`D:\web\rune` here): the crates under `crates/`, the patched crates under
  `vendor/`. No `rev`, no `version` requirement, and never two sources for one Rune crate.
- That relative path is the whole pin, and it is not reproducible. `Cargo.lock` records a path
  package without a source, so it cannot tell two checkouts apart; quote
  `git -C ../rune rev-parse --short HEAD` when recording what a result was tested against.
- The checkout is shared with other apps (for example `D:\web\totp`) and follows upstream `dev`,
  which a five-hourly job fast-forwards. One broken upstream commit breaks every app pointing
  here at once, and no app can sit on an older rev while another moves.
- A clone must sit next to this repo. A machine or CI job with only this repository cannot build
  it: clone `https://github.com/anomalyco/rune` into `../rune` first (this repo has no CI yet; a
  CI job that appears must do that before its first cargo step). Restoring the `rev = "..."` form
  is a temporary experiment, not the committed shape.
- Keep the `[patch.crates-io]` entries identical to `../rune/Cargo.toml`'s own
  `[patch.crates-io]`: Cargo does not inherit a dependency's patches, so a crate Rune patches and
  this app does not would be built twice from two sources. The set moves with upstream — it is five
  crates now (`wgpu-hal`, `naga`, `winit`, `sctk-adwaita`, `parley_engine`), because the vendored
  accesskit crates became path dependencies named `rune-accesskit-*` and are no longer patched.
  A stale entry fails every build with "patch location ... does not contain packages matching".
- A suspected framework bug is checked against the current `../rune` head first, then a fix
  follows **Framework fixes**.
- After the checkout moves (a refresh or a manual pull) run `cargo check --all-targets` and
  `rune check`, confirm Cargo prints no "Patch ... was not used" warning, and re-verify the
  **Finding Rune answers** table — the facts in **Learnings** were checked against one head and a
  moving head can invalidate them.
- Never hand-edit the Rune entries in `Cargo.lock`; a path change updates them on the next cargo
  run. Never add private patches for Rune's forks.
- `edition = "2024"`; keep `#![deny(unsafe_code)]` at the crate root.

## 长任务与后台执行

后台任务只在**结束时**回报一次，没有心跳：一个挂住的进程不会自己叫醒会话，而工具说明又明确
要求“不要轮询、不要重复运行”。两条叠加的结果就是——挂死 = 永远没有事件。所以“能挂住”的命令
不许直接丢后台，按下面做：

- 新命令、新脚本第一次跑，先用最便宜的方式证明它真的在跑：`scripts\run-wallet.cmd` 用
  `POLYGON_WALLET_DRY_RUN=1` 自检参数解析，构建用 `-List` / `--list-scenes` 这种会自己退出的
  入口；参数或入口对不上，干跑立刻就露馅，而不是等半小时。第一次就全量后台、还只等完成通知，
  是这次空转半小时的直接原因。
- 后台命令必须有上限：总时限，或“超过 10 分钟没有新输出”就杀掉并以非 0 退出
  （`Start-Job` + `Wait-Job -Timeout`、`Wait-Process -Timeout`，或一个看门狗循环）。这样完成
  通知一定会来，最坏是一次明确的失败，而不是永久沉默。`-Watch` 这类本来就长期运行的模式只在
  用户自己的窗口里跑，永远不后台。
- 启动后 60–90 秒做一次存活检查（只看一次，不循环）：进程表里该有几条、日志尾部是否在长、
  CPU 是否在动。进程数翻倍或日志不动就是卡住，立刻停掉并报证据。
  ```sh
  ps -eo pid,etime,stat,args | grep -E 'cargo|rustc|polygon-wallet' | grep -v grep | cut -c1-160
  ```
  ```powershell
  Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match 'run-wallet\.ps1|cargo' } |
      Select-Object ProcessId, ParentProcessId, Name
  ```
- 卡住时先停、再查：不要一边留着一堆进程一边继续改代码。
## 并发与冲突

工作区可能同时被另一个会话、编辑器或常驻的 `./dev.sh` 改动。**先查，再改**：只有真正冲突
（同一处改动，或改完互相编译/测试不过）才暂停；同一文件的不同位置可以并行，但改前要重读最新内容，
不要基于旧内容继续写，也不要覆盖对方的改动。

先查的时机（任一出现就先查，不必然停）：

- `git status` 里有自己没写过的改动，或自己刚写的文件内容、mtime 对不上。
- 构建/测试报错指向没动过的文件，`cargo` 提示文件在编译期间被改，或 `./dev.sh` 在没人保存时
  自己重启、重复重启。
- 界面或 `--tree` 结果与自己刚改的代码不符（典型是另一个会话刚重建过）。

怎么查（照抄即可，不用试探）：

```sh
# 一定加 cut：rustc / AppImage 的命令行有几百 KB，会把结果淹掉
ps -eo pid,ppid,etime,stat,args | grep -E 'dev\.sh|cargo-watch|cargo (run|build|check|test)|rune dev|polygon-wallet' | grep -v grep | cut -c1-160
git status --short && git diff --stat && git log --oneline -3
stat -c '%y %n' src/*.rs src/ui/*.rs 2>/dev/null | sort -r | head
```

- 进程表里本项目的 `cargo-watch` 只该有一条，`polygon-wallet` 只该有一份；多出来的或
  `etime` 很新且不是自己起的，就是并发。
- Code Mode 里再调 `tools.automation.list()` 排除定时任务，并确认本会话没有后台 shell / 子代理
  在写同一批文件。
- `git diff --stat` 里出现自己没改的文件 = 有另一个写者，按下面的处置判断是否冲突。

处置：

- 先判断是否真的冲突：对方的改动与自己的不在同一行/同一函数，且改完仍能
  `cargo check --all-targets && cargo test`，就可以继续。同一文件的不同段落（例如对方改文档、自己改代码，
  或同一文件的两处）不算冲突；同一函数/同一段、互相依赖，或一方改动会让另一方的构建/测试失败，
  才算冲突。
- 继续时：先重读要改的区域（`git diff <file>` / 读文件），用精确的 `edit` 替换，不要用整文件
  `write` 覆盖；改完立即编译/测试，出现对方留下的错误就停下确认。
- 真冲突 → 停止编辑冲突处，把证据（pid、命令、`git status`、双方 diff）给用户，问等待、让出
  还是合并。不要 `git checkout --`、`git reset --hard`、`git stash` 掉别人的改动，不要杀别人的
  `dev.sh` 守望进程本身（它跑起来的那个窗口按 **测试前先关掉已经开着的程序** 可以直接关）。
- 只是 `./dev.sh` 在重建 → 等进程表里这一轮 `cargo` / `polygon-wallet` 结束再验证截图，
  不要同时开第二个窗口或再跑一次 `./dev.sh`。
- 确认没有并发，或只是非冲突并发 → 继续编辑，完成并按 Git 一节提交，只暂存自己改的文件/hunk。

## Git

- 每次修改完代码都要提交到本地 git 仓库（`git add -A && git commit`），不要把改完的代码留在未提交状态。
- 有并发会话时只 `git add <自己改的文件>`，不要 `git add -A` 把别人未完成的改动带进提交；
  同一文件里混有别人未提交的改动时，用 `git add -p` 只暂存自己的 hunk，分不开就先等对方提交。

## Don't

- Don't put app code in the Rune checkout, leave `../rune` dirty (the refresh job skips a dirty
  tree), or patch Rune crates inside this repo. A framework fix follows **Framework fixes**; it
  goes upstream only with the user's agreement.
- Don't commit `target/`, snapshots, videos or logs unless a doc links to them.
- Don't write into `~/.cargo/git/checkouts/` (a Cargo cache), and don't claim a capability the
  code has no path to.
