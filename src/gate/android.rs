//! Android system unlock: the OS-owned `BiometricPrompt` (or the device
//! credential), which belongs to the activity and therefore answers asynchronously.
//!
//! Rune exposes that prompt as `Tx::request_user_presence`; this app requests it from `tick`
//! and applies the answer in the callback. There is no blocking call to put on a worker, so this
//! gate reports `requests_from_ui` and `status`/`unlock` are never used on the Android path.
//! API 26 has `KeyguardManager`; API 28+ has `BiometricPrompt`; a device with neither reports
//! `Unavailable` and the lock screen falls back to the typed app password.
//!
//! No key material is handled here. Do not add a custom `RuneActivity` subclass or a JNI
//! bridge: the framework API is the path.

use super::{GateError, GateStatus, SystemGate};

pub(super) struct AndroidGate;

impl SystemGate for AndroidGate {
    fn status(&self) -> GateStatus {
        // Fail safe if anything ever reaches the blocking path: the UI prompt is the only way
        // in, so a caller that is not using it must fall back to the app password.
        GateStatus::Unsupported
    }

    fn unlock(&self) -> Result<(), GateError> {
        Err(GateError::Unavailable)
    }

    fn requests_from_ui(&self) -> bool {
        true
    }

    fn method_key(&self) -> &'static str {
        "lock.method_android"
    }
}
