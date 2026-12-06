//! The fallback for a target with no wired system lock (today: Android).
//!
//! Android's `BiometricPrompt` needs the live `FragmentActivity`, and Rune's Android host keeps
//! its activity inside `dev.rune.RuneActivity` without exposing a prompt hook. Rather than claim
//! a gate the code cannot call, this reports `Unsupported` and the lock screen asks for the app
//! password. Wiring it needs an upstream Rune host method, not a screen change.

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
