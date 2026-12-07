//! The fallback for a target with no wired system lock (today: Android).
//!
//! Upstream Rune now exposes `Tx::request_user_presence` (Android `BiometricPrompt`, API 26+), but
//! it answers through a callback while `SystemGate::unlock` is a blocking worker call. Until the
//! lock path can land that answer asynchronously in `tick`, this reports `Unsupported` and the
//! lock screen asks for the app password. Do not add a custom `RuneActivity` subclass or a JNI
//! bridge for it; the framework API is the path.

use super::{GateError, GateStatus, SystemGate};

pub(super) struct UnsupportedGate;

impl SystemGate for UnsupportedGate {
    fn status(&self) -> GateStatus {
        GateStatus::Unsupported
    }

    fn unlock(&self) -> Result<(), GateError> {
        Err(GateError::Unavailable)
    }

    fn method_key(&self) -> &'static str {
        "lock.method_system"
    }
}
