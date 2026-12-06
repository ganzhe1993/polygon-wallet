#![allow(unsafe_code)]
//! Windows Hello through `Windows.Security.Credentials.UI.UserConsentVerifier`.
//!
//! The calls block, so `State` runs them on a worker thread. `RoInitialize` is the one unsafe
//! call here: WinRT needs an apartment on the worker thread and the `windows` crate exposes it
//! as a raw function. No key material is handled in this module.

use windows::Security::Credentials::UI::{
    UserConsentVerificationResult, UserConsentVerifier, UserConsentVerifierAvailability,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::HSTRING;

use super::{GateError, GateStatus, SystemGate};

pub(super) struct WindowsGate;

impl SystemGate for WindowsGate {
    fn status(&self) -> GateStatus {
        ensure_apartment();
        match UserConsentVerifier::CheckAvailabilityAsync().and_then(|operation| operation.join()) {
            Ok(availability) if availability == UserConsentVerifierAvailability::Available => {
                GateStatus::Ready
            }
            // A busy device can be asked again; it must not turn into the password fallback.
            Ok(availability) if availability == UserConsentVerifierAvailability::DeviceBusy => {
                GateStatus::Ready
            }
            Ok(availability)
                if availability == UserConsentVerifierAvailability::NotConfiguredForUser =>
            {
                GateStatus::NeedsSetup
            }
            Ok(_) => GateStatus::Unsupported,
            // A failed WinRT call is not evidence that the platform has no gate. Keep the user on
            // the system path (settings + retry) instead of opening the password fallback.
            Err(_) => GateStatus::NeedsSetup,
        }
    }

    fn unlock(&self) -> Result<(), GateError> {
        ensure_apartment();
        let message = HSTRING::from(crate::i18n::t("lock.hello_prompt"));
        let result = UserConsentVerifier::RequestVerificationAsync(&message)
            .and_then(|operation| operation.join())
            .map_err(|_| GateError::Unavailable)?;
        if result == UserConsentVerificationResult::Verified {
            Ok(())
        } else if result == UserConsentVerificationResult::NotConfiguredForUser {
            Err(GateError::Unavailable)
        } else {
            Err(GateError::Denied)
        }
    }

    fn method_key(&self) -> &'static str {
        "lock.method_windows"
    }

    fn open_setup(&self) -> bool {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", "ms-settings:signinoptions"])
            .spawn()
            .is_ok()
    }
}

fn ensure_apartment() {
    // SAFETY: RoInitialize initializes the calling thread's WinRT apartment only. A failure is
    // either "already initialized" or a different apartment mode; the factory calls below work
    // in both cases, so the error is deliberately ignored.
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
}
