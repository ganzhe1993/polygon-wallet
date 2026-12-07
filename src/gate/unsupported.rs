//! The fallback for a target with no wired system lock (web, embedded views, Android builds
//! where the framework never reports a prompt through `Tx::request_user_presence`).
//!
//! Android itself uses `src/gate/android.rs` and the framework's asynchronous prompt;
//! this gate is only the fail-safe that lets the lock screen ask for the app password.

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
