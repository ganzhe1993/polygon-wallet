#![allow(unsafe_code)]
//! Windows Hello through `Windows.Security.Credentials.UI.UserConsentVerifier`.
//!
//! The calls block, so `State` runs them on a worker thread. `RoInitialize` and the interop
//! factory are the unsafe calls here: WinRT needs an apartment on the worker thread, and a
//! desktop app must hand the verification dialog its own window or Windows parks it as an
//! unowned top-level window in the corner of the primary monitor. No key material is handled in
//! this module.

use windows::Security::Credentials::UI::{
    UserConsentVerificationResult, UserConsentVerifier, UserConsentVerifierAvailability,
};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::WinRT::{
    IUserConsentVerifierInterop, RO_INIT_MULTITHREADED, RoGetActivationFactory, RoInitialize,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsWindowVisible,
};
use windows::core::{BOOL, HSTRING};
use windows_future::IAsyncOperation;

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
        // The owned form centers the dialog on the app window. Without a window (the app is
        // hidden, or EnumWindows found none) fall back to the app-less call rather than fail.
        let result = match app_window() {
            Some(window) => request_for_window(window, &message),
            None => UserConsentVerifier::RequestVerificationAsync(&message)
                .and_then(|operation| operation.join()),
        };
        let result = result.map_err(|_| GateError::Unavailable)?;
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

    fn can_open_setup(&self) -> bool {
        true
    }

    fn open_setup(&self) -> bool {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", "ms-settings:signinoptions"])
            .spawn()
            .is_ok()
    }
}

/// Asks for verification with the app window as the dialog's owner.
///
/// `UserConsentVerifier::RequestVerificationAsync` is the UWP form: it has no window parameter,
/// so Windows shows the prompt as an unowned window at the default position (the top-left of the
/// primary monitor) instead of centering it on the app. Desktop apps are documented to go through
/// `IUserConsentVerifierInterop::RequestVerificationForWindowAsync`, which also makes the prompt
/// modal and brings the app forward.
fn request_for_window(
    window: HWND,
    message: &HSTRING,
) -> windows::core::Result<UserConsentVerificationResult> {
    // SAFETY: `window` is this process's top-level window from `app_window`; the returned
    // operation is joined on this thread before the interop reference drops.
    unsafe {
        interop_factory()?
            .RequestVerificationForWindowAsync::<IAsyncOperation<UserConsentVerificationResult>>(
                window, message,
            )
            .and_then(|operation| operation.join())
    }
}

/// The interop factory for the same runtime class `UserConsentVerifier` lives behind.
fn interop_factory() -> windows::core::Result<IUserConsentVerifierInterop> {
    let class = HSTRING::from("Windows.Security.Credentials.UI.UserConsentVerifier");
    // SAFETY: the call returns an owned COM pointer for the requested interface and owns its
    // reference; Rust drops it with the returned value.
    unsafe { RoGetActivationFactory(&class) }
}

/// The app's own top-level window.
///
/// Rune exposes no native handle, and this app owns exactly one window (the fixed phone frame),
/// so the first visible, unowned top-level window of this process is the one to own the prompt.
/// EnumWindows walks in Z order, so the first match is the window the user is looking at.
fn app_window() -> Option<HWND> {
    struct Search {
        process: u32,
        found: Option<HWND>,
    }

    unsafe extern "system" fn visit(window: HWND, param: LPARAM) -> BOOL {
        // SAFETY: EnumWindows passes back the `&mut Search` handed to it as `lparam`.
        let search = unsafe { &mut *(param.0 as *mut Search) };
        let mut process = 0u32;
        // SAFETY: the system just enumerated this window handle.
        unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
        if process != search.process {
            return BOOL(1);
        }
        // SAFETY: an unowned window is a top-level window; owned ones are dialogs and popups.
        let unowned = unsafe { GetWindow(window, GW_OWNER) }.is_err();
        // SAFETY: the handles come from EnumWindows and are only read here.
        if unowned && unsafe { IsWindowVisible(window) }.as_bool() {
            search.found = Some(window);
            return BOOL(0);
        }
        BOOL(1)
    }

    let mut search = Search {
        process: std::process::id(),
        found: None,
    };
    // SAFETY: `visit` reads exactly the `&mut Search` its `lparam` points at, and the pointer is
    // valid for the whole (synchronous) enumeration. A FALSE return is not an error for us.
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(&mut search as *mut Search as isize));
    }
    search.found
}

fn ensure_apartment() {
    // SAFETY: RoInitialize initializes the calling thread's WinRT apartment only. A failure is
    // either "already initialized" or a different apartment mode; the factory calls below work
    // in both cases, so the error is deliberately ignored.
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interop_factory_is_reachable() {
        // No prompt is shown: this only proves the activation class name resolves on this
        // Windows build, which `unlock` depends on before it can own the dialog.
        ensure_apartment();
        assert!(interop_factory().is_ok());
    }
}
