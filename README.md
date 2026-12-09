# Polygon Wallet

A single-signature Polygon wallet for Windows, Linux, macOS, iOS and Android, written in Rust
and drawn with [Rune](https://github.com/anomalyco/rune).

Keys are sealed with one app password (Argon2id + XChaCha20-Poly1305) and kept in the OS key
vault. Wallet rows live in Cloudflare D1, encrypted client-side, with a standard Ethereum
keystore v3 backup. Mainnet only, one EOA per wallet, nine languages.

## Phone first

The interface is built for a phone: one 390-point-wide column, the same screens on every target.
On iOS and Android it is the whole screen. On desktop it opens as a fixed, centred 390 × 844
window that cannot be resized or maximised, and on a tablet it is a fixed-width column in the
middle of the screen. That is deliberate, not a placeholder — the desktop build shows exactly
the app a phone shows.

## Screens

<table>
  <tr>
    <td align="center"><img src="docs/screenshots/wallets.png" width="195" alt="Wallet list"></td>
    <td align="center"><img src="docs/screenshots/wallet.png" width="195" alt="Wallet with activity"></td>
    <td align="center"><img src="docs/screenshots/send-review.png" width="195" alt="Review a transfer"></td>
    <td align="center"><img src="docs/screenshots/receive.png" width="195" alt="Receive"></td>
  </tr>
  <tr>
    <td align="center">Wallets</td>
    <td align="center">Wallet</td>
    <td align="center">Review</td>
    <td align="center">Receive</td>
  </tr>
  <tr>
    <td align="center"><img src="docs/screenshots/send-sent.png" width="195" alt="Sent"></td>
    <td align="center"><img src="docs/screenshots/tx-detail.png" width="195" alt="Transaction detail"></td>
    <td align="center"><img src="docs/screenshots/backup.png" width="195" alt="Back up key"></td>
    <td align="center"><img src="docs/screenshots/settings.png" width="195" alt="Settings in the light theme"></td>
  </tr>
  <tr>
    <td align="center">Sent</td>
    <td align="center">Transaction</td>
    <td align="center">Backup</td>
    <td align="center">Settings (light)</td>
  </tr>
</table>

The screenshots are headless captures of the app's own scenes, taken at 2x:

```sh
cargo run -- --snap docs/screenshots/wallet.png --scene home-activity --settle --scale 2
```
