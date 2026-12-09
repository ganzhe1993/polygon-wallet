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

## Build

Rune is a path dependency on a sibling checkout:

```sh
git clone https://github.com/anomalyco/rune ../rune
cargo run
```

`scripts/run-wallet.cmd` (Windows) or `./dev.sh` builds and opens the window; `AGENTS.md`
covers the rest.

## Security

This is a hot wallet, designed for small, everyday, high-frequency payments, not a savings vault:
there is no secure element, no multisig and no separate hardware signer. [SECURITY.md](SECURITY.md) covers the
threat model, what the encryption does and does not protect, and why absolute security means a
different, physically separate signer (an ESP32 board plus a phone app).

## License

MIT
