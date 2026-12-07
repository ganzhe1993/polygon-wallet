#![allow(unsafe_code)]
//! Touch ID / Face ID through `LAContext.evaluatePolicy`.
//!
//! `DeviceOwnerAuthentication` accepts biometrics or the device passcode, so a device with
//! biometrics disabled still has a system-owned gate. The reply block runs on a private queue;
//! this module blocks the worker thread on a channel until it fires. No key material is handled
//! here.

use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_foundation::{NSError, NSString};
use objc2_local_authentication::{LAContext, LAPolicy};

use super::{GateError, GateStatus, SystemGate};

/// Long enough for a slow Face ID / passcode prompt, short enough to give the screen an answer
/// if the system never calls the reply block.
const PROMPT_TIMEOUT: Duration = Duration::from_secs(120);

pub(super) struct AppleGate;

impl SystemGate for AppleGate {
    fn status(&self) -> GateStatus {
        let policy = LAPolicy::DeviceOwnerAuthentication;
        // SAFETY: LAContext and canEvaluatePolicy are the documented LocalAuthentication calls;
        // the context is local to this function and the policy is a constant.
        let context = unsafe { LAContext::new() };
        match unsafe { context.canEvaluatePolicy_error(policy) } {
            Ok(()) => GateStatus::Ready,
            Err(_) => GateStatus::NeedsSetup,
        }
    }

    fn unlock(&self) -> Result<(), GateError> {
        let policy = LAPolicy::DeviceOwnerAuthentication;
        // SAFETY: as in status(); the context stays alive until the reply has arrived.
        let context = unsafe { LAContext::new() };
        if unsafe { context.canEvaluatePolicy_error(policy) }.is_err() {
            return Err(GateError::Unavailable);
        }
        let (sender, receiver) = mpsc::channel();
        let reply = RcBlock::new(move |success: Bool, _error: *mut NSError| {
            let _ = sender.send(success.as_bool());
        });
        let reason = NSString::from_str(&crate::i18n::t("lock.apple_prompt"));
        // SAFETY: evaluatePolicy is the documented prompt; the block is kept alive until the
        // method returns, and the context is kept alive until the reply arrives.
        unsafe {
            context.evaluatePolicy_localizedReason_reply(policy, &reason, &reply);
        }
        match receiver.recv_timeout(PROMPT_TIMEOUT) {
            Ok(true) => Ok(()),
            _ => Err(GateError::Denied),
        }
    }

    fn method_key(&self) -> &'static str {
        "lock.method_apple"
    }

    fn can_open_setup(&self) -> bool {
        true
    }

    fn open_setup(&self) -> bool {
        std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.Touch-ID-Settings.extension")
            .spawn()
            .is_ok()
    }
}
