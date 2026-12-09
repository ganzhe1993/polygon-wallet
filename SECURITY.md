# Security

This is a **hot wallet**, and it is designed to be one. It targets everyday, small-value,
high-frequency use: paying for something small, moving a little POL, checking an address. It is
not a savings vault and it is not built to be one.

## What the design does

- **Keys are never stored in plaintext.** One app password derives an Argon2id key that seals a
  random master; the master seals every wallet key and profile with XChaCha20-Poly1305. A raw key
  exists only inside a zeroizing buffer, for one signature, QR display or backup.
- **The two secrets that unlock the app live in the OS key vault** (Windows Credential Manager,
  macOS/iOS Keychain, Secret Service, Android Keystore), sealed once more under a fixed key
  that ships in every build. That layer is **obfuscation, not a second factor**: code running as
  the user can recover it. It exists so a vault record that leaks on its own — a keyring file
  copied off disk, a credential backup — is ciphertext instead of a working password and token.
- **Cloud rows are ciphertext.** Wallet rows live in Cloudflare D1 and are sealed client-side
  before they are sent. The D1 API token is account-level database admin, so it is treated as
  such: it lives in the vault and nowhere else, and only the envelope keeps it from reading keys.
- **Two presence checks.** A launch opens on a platform user-presence prompt (Windows Hello,
  `LAContext`, `fprintd`/`pkexec`, Android `BiometricPrompt`), and signing or showing the raw
  key asks the platform again. These are presence checks, not key bindings: they stop a person
  at an unlocked machine, not code running as you.
- **Backups are standard.** The file backup is an Ethereum keystore v3 JSON encrypted with the
  app password, recoverable by MetaMask, Geth and similar wallets without this app.

## What it does not do

- **No secure element and no hardware isolation.** The key is decrypted in this process, on this
  machine, inside the operating system that also runs the network stack.
- **No multisig, no threshold, no second signer.** One EOA, one signature. A user who needs that
  should use a dedicated multisig wallet.
- **The cloud is a copy, not a guarantee.** D1 Time Travel keeps deleted rows for about 30 days,
  so "removed" means removed from this app, not gone from Cloudflare. There is no key escrow and
  no password reset: losing the app password loses the keys.
- **A compromised device is out of scope.** Malware with the user's privileges, a keylogger, a
  modified build or a hostile OS can read what the app reads.

## If you need absolute security

Do not keep more on this wallet than you would carry in a pocket.

For amounts you cannot afford to lose, the honest answer is a **fully offline, air-gapped
signer**: an ESP32 development board that holds the key and does nothing but sign, plus a phone
app that builds the transaction, shows it as a QR code and broadcasts the signed result — with
the board never connected to a network and the phone never seeing the seed. That is a different
project with a different threat model; this app deliberately trades that isolation for a
one-tap, everyday experience.
