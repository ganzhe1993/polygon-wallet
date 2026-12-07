//! The system lock in front of the wallet.
//!
//! Every launch must pass a user-presence check owned by the operating system before any wallet
//! screen is drawn: Windows Hello, Touch ID / device passcode, Android biometrics, or on Linux
//! fprintd with pkexec as the password fallback. The check is a **gate**, not the key store: the
//! two secrets stay in [`crate::keystore`] (wrapped by [`crate::pepper`]). A transfer asks the
//! same gate again in `run_send` before it opens the wallet key, so a session left unlocked on
//! screen cannot spend on its own.
//!
//! A target with no callable system lock reports [`GateStatus::Unsupported`]; the lock screen
//! then asks for the app password instead, which is a real secret the user typed at setup.
//! "Unsupported" is never treated as unlocked.
//!
//! The gate stops a person walking up to an unlocked desktop; it does not stop code running as
//! the user, which can call this module or patch it out. `AGENTS.md` records that trade.

use std::sync::Arc;

#[cfg(any(target_os = "android", test))]
mod android;
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(any(
    target_os = "windows",
    target_os = "linux",
    target_os = "macos",
    target_os = "ios",
    target_os = "android"
)))]
mod unsupported;
#[cfg(target_os = "windows")]
mod windows;

/// What the platform can offer right now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GateStatus {
    /// A method is enrolled; [`SystemGate::unlock`] can ask for it.
    Ready,
    /// The capability exists but nothing is enrolled or configured.
    NeedsSetup,
    /// No platform gate is compiled in or callable.
    Unsupported,
}

/// Why an unlock attempt did not grant access.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GateError {
    /// The user cancelled or the system refused.
    Denied,
    /// The method cannot run right now (device busy, not enrolled, service missing).
    Unavailable,
}

/// One platform's system-owned user-presence check.
///
/// `status` and `unlock` may block (the Windows and Apple calls do); `State` runs them on a
/// worker thread and applies the answer in `tick`.
pub trait SystemGate: Send + Sync {
    fn status(&self) -> GateStatus;
    fn unlock(&self) -> Result<(), GateError>;
    /// Best-effort: open the OS page where the user enrolls the method.
    fn open_setup(&self) -> bool {
        false
    }
    /// Whether `open_setup` can actually open an enrollment page on this target, so the lock
    /// screen does not draw a dead button.
    fn can_open_setup(&self) -> bool {
        false
    }
    /// Whether user presence must be requested through `Tx::request_user_presence` from the UI
    /// thread instead of the blocking `unlock`. Android's prompt is owned by the activity.
    fn requests_from_ui(&self) -> bool {
        false
    }
    /// The i18n key naming the method on the lock screen.
    fn method_key(&self) -> &'static str {
        "lock.method_system"
    }
}

/// The gate for this target. Windows, Linux and Apple use blocking calls on a worker; Android
/// uses the framework's asynchronous prompt (`requests_from_ui`); a target without a wired
/// method returns [`UnsupportedGate`], and the lock screen falls back to the app password.
pub fn platform() -> Arc<dyn SystemGate> {
    #[cfg(target_os = "windows")]
    return Arc::new(windows::WindowsGate);
    #[cfg(target_os = "linux")]
    return Arc::new(linux::LinuxGate);
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    return Arc::new(apple::AppleGate);
    #[cfg(target_os = "android")]
    return Arc::new(android::AndroidGate);
    #[cfg(not(any(
        target_os = "windows",
        target_os = "linux",
        target_os = "macos",
        target_os = "ios",
        target_os = "android"
    )))]
    return Arc::new(unsupported::UnsupportedGate);
}

/// A deterministic gate for tests and lock-screen fixtures.
#[cfg(test)]
pub struct FakeGate {
    pub status: GateStatus,
    pub grant: std::sync::atomic::AtomicBool,
    /// Answer `requests_from_ui` so a test drives the asynchronous prompt.
    pub ui_presence: bool,
}

#[cfg(test)]
impl FakeGate {
    pub fn new(status: GateStatus, grant: bool) -> Self {
        Self {
            status,
            grant: std::sync::atomic::AtomicBool::new(grant),
            ui_presence: false,
        }
    }

    /// A gate whose check is the asynchronous UI prompt (Android's shape).
    pub fn with_ui_presence() -> Self {
        Self {
            status: GateStatus::Ready,
            grant: std::sync::atomic::AtomicBool::new(true),
            ui_presence: true,
        }
    }
}

#[cfg(test)]
impl SystemGate for FakeGate {
    fn status(&self) -> GateStatus {
        self.status
    }

    fn unlock(&self) -> Result<(), GateError> {
        if self.grant.load(std::sync::atomic::Ordering::SeqCst) {
            Ok(())
        } else {
            Err(GateError::Denied)
        }
    }

    fn requests_from_ui(&self) -> bool {
        self.ui_presence
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Android gate has no blocking call: the lock and the send flow reach it through
    /// `Tx::request_user_presence`. This compiles the module on every host so its contract is
    /// checked even when no Android target is installed.
    #[test]
    fn the_android_gate_asks_through_the_ui() {
        let gate = android::AndroidGate;
        assert!(gate.requests_from_ui());
        assert_eq!(gate.method_key(), "lock.method_android");
        assert_eq!(
            gate.status(),
            GateStatus::Unsupported,
            "a caller that is not using the UI prompt must fall back to the password"
        );
        assert!(gate.unlock().is_err());
    }
}
