//! Linux system sign-in: fprintd first, pkexec as the password fallback.
//!
//! `pkexec` is polkit's "execute as another user" helper; on a default desktop its internal
//! action asks for the administrator password, not a fingerprint, and it unlocks no key. The
//! lock screen therefore says "fingerprint or system sign-in" rather than claiming biometrics.
//! `fprintd-verify` is tried first because it is the real user-presence check when a reader is
//! enrolled. No key material is handled here.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use super::{GateError, GateStatus, SystemGate};

pub(super) struct LinuxGate;

impl SystemGate for LinuxGate {
    fn status(&self) -> GateStatus {
        if find("fprintd-verify").is_some() || find("pkexec").is_some() {
            GateStatus::Ready
        } else {
            GateStatus::Unsupported
        }
    }

    fn unlock(&self) -> Result<(), GateError> {
        if let Some(tool) = find("fprintd-verify") {
            if run(&tool, &[]) {
                return Ok(());
            }
        }
        if let Some(tool) = find("pkexec") {
            // The internal agent wants a terminal this GUI app does not have; a desktop session
            // registers its own polkit agent, which draws the system prompt.
            if run(&tool, &["--disable-internal-agent", "/bin/true"]) {
                return Ok(());
            }
            return Err(GateError::Denied);
        }
        Err(GateError::Unavailable)
    }

    fn method_key(&self) -> &'static str {
        "lock.method_linux"
    }

    fn open_setup(&self) -> bool {
        // Enrollment is a terminal command or a desktop settings page; there is no portable
        // URI to open. The lock screen carries the instruction instead.
        false
    }
}

fn find(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())
}

fn run(tool: &PathBuf, arguments: &[&str]) -> bool {
    Command::new(tool)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}
