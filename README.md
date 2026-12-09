# Polygon Wallet

A single-signature Polygon wallet for Windows, Linux, macOS, iOS and Android, written in Rust
and drawn with [Rune](https://github.com/anomalyco/rune).

Keys are sealed with one app password (Argon2id + XChaCha20-Poly1305) and kept in the OS key
vault. Wallet rows live in Cloudflare D1, encrypted client-side, with a standard Ethereum
keystore v3 backup. Mainnet only, one EOA per wallet, nine languages.

## Build

Rune is a path dependency on a sibling checkout:

```sh
git clone https://github.com/anomalyco/rune ../rune
cargo run
```

`scripts/run-wallet.cmd` (Windows) or `./dev.sh` builds and opens the window; `AGENTS.md`
covers the rest.

## License

MIT
