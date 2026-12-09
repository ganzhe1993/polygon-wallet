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

For amounts you cannot afford to lose, the honest answer is a physically separate signer: a
small board that owns the key for its whole life, and a phone that builds the transaction and
broadcasts the result. A working DIY design looks like this:

- **The key never leaves the board.** An ESP32-S3 with an AMOLED screen, one physical button, a
  battery and a Micro SD slot holds the private key. The phone app stores no key at all.
- **The phone is the password vault.** It generates a 32-character password and keeps it in the
  iOS Keychain (`ThisDeviceOnly`, biometric access control) or the Android Keystore (StrongBox,
  `AUTH_BIOMETRIC_STRONG`), behind Face ID or a strong fingerprint. Nothing unlocks without it.
- **The key is generated on the board and sealed there.** Hardware TRNG (stirred with a timestamp
  and the phone's password) produces the key; AES-256-GCM under a password-derived key seals it
  in flash, protected by Secure Boot v2 and flash encryption, so a stolen board cannot be
  reflashed to capture the next password. The plaintext key exists in RAM only for one signature,
  then is zeroed.
- **Encrypted Bluetooth, paired in person.** Phone and board pair with a six-digit code shown on
  the board and compared on the phone, so the password never crosses an open link.
- **What you see is what you sign.** The board receives the raw transaction, decodes it itself,
  and shows the full recipient, amount and fee on its own screen. Nothing is signed until the
  user has compared that screen and pressed the physical button — a compromised phone can only
  ask for a transaction that is visible and refusable.
- **Backup is the sealed record plus the password.** The same encrypted blob is written to the
  Micro SD card, so a lost or broken board is restored on new hardware from the card and the
  password. The paper copy of the password is the recovery root.

The trade is real: no certified secure element, no multisig, and a determined physical attacker
with lab equipment is out of scope for a DIY build. It is still a different class of wallet from
this one, which deliberately trades that isolation for a one-tap, everyday experience.

## The part no hardware can fix

A device protects a key; it cannot protect a person. The one who can actually take your money is
rarely a remote attacker with a laboratory — it is usually someone near you: a relative, a
housemate, a colleague, someone you hand your phone to for a minute. Unguarded, they have many
ways in: a glance at the paper password, watching you unlock, "helping" with setup, borrowing the
phone, or simply taking the board. And once it is known that a wallet holds real money, some of
them will not stop at trickery; a direct threat to your physical safety is a real way this ends.

So the last rule is social, not technical: keep the balance small, keep the paper and the card
somewhere the people you live with cannot reach, do not discuss what the wallet holds, and treat
the ability to press *send* as worth more than the money it moves.
