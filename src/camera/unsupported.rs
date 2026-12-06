//! Targets without a camera backend (Android and the web).
//!
//! Android needs a Camera2/JNI bridge and the web needs `getUserMedia`; neither is wired in
//! this build, so the scan screen reports that no camera is available and the image picker
//! stays available. This is a capability gap, not a hidden success path.

use super::{Camera, Error};

pub fn available() -> bool {
    false
}

pub fn open() -> Result<Box<dyn Camera>, Error> {
    Err(Error::Unsupported)
}