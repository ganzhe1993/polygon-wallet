//! Cross-platform camera capture for the address QR scanner.
//!
//! The rest of the app asks two questions: whether this device can offer a camera
//! (`available`) and how to open one (`open`). The concrete backend is selected by target:
//!
//! | target | backend |
//! | --- | --- |
//! | Linux | Video4Linux2 through nokhwa |
//! | Windows | MediaFoundation through nokhwa |
//! | macOS | AVFoundation through nokhwa |
//! | iOS | AVFoundation through the objc2 bridge in `ios.rs` |
//! | Android / other | none: the image picker is the only camera-free path |
//!
//! Every frame is straight-alpha RGBA8, top row first, so the same buffer feeds
//! `rune::Pixels` for the preview and `crate::qr::decode_rgba` for detection. Decoding is
//! throttled to roughly 8 Hz; a 720p symbol pass on every 30 fps frame would only burn CPU.
//!
//! A camera is optional. When none exists, the device is busy or permission is denied,
//! `open` returns an error and the scan screen shows the reason while keeping the image
//! picker available. Nothing here panics on a missing or hostile device.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// One captured frame, ready for both preview and decoding.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// Straight-alpha RGBA8, `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

/// Failure to enumerate or open a camera. The UI shows one camera sentence for all of
/// them; the image picker stays available in every case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// This target has no capture backend compiled in (Android / web).
    #[allow(dead_code)]
    Unsupported,
    /// No camera device is present.
    NotFound,
    /// The device exists but could not be opened (busy, permission denied, unplugged).
    Busy,
    /// A frame could not be captured or converted to RGBA.
    Frame,
}

impl Error {
    pub fn key(self) -> &'static str {
        match self {
            Self::Unsupported | Self::NotFound => "scan.no_camera",
            Self::Busy => "scan.camera_busy",
            Self::Frame => "scan.camera_frame",
        }
    }
}

/// A live capture session. `next_frame` blocks until a frame arrives or the timeout passes.
/// Dropping the session releases the device. The camera stays on its dedicated thread, so
/// the backend handle never has to cross threads.
pub trait Camera {
    fn next_frame(&mut self, timeout: Duration) -> Result<Frame, Error>;
}

/// Whether this build can offer a camera at all (a compiled backend with one device).
/// This enumerates devices, so call it from a handler, never from `view` or a frame.
pub fn available() -> bool {
    platform::available()
}

/// Open the first usable camera. Callers treat every error as "use the image picker".
pub fn open() -> Result<Box<dyn Camera>, Error> {
    platform::open()
}

/// Start the capture loop. It owns the device until a code is found, `stop` is set, or
/// capture fails. Frames paint straight into `preview` with `Pixels::set`, which wakes only
/// the windows showing it. A hit or a failure lands in `latest`; `poll` drains it on the UI
/// thread, so no app state is ever mutated from the capture thread.
pub fn spawn(
    preview: rune::Pixels,
    latest: Arc<rune::Latest<Result<String, Error>>>,
    stop: Arc<AtomicBool>,
    started: Arc<AtomicBool>,
) {
    let _ = std::thread::Builder::new()
        .name("qr-camera".into())
        .spawn(move || {
            use std::time::Instant;

            let mut camera = match open() {
                Ok(camera) => camera,
                Err(error) => {
                    latest.request((), move |_| Err(error));
                    return;
                }
            };
            let mut last_decode = Instant::now() - Duration::from_secs(1);
            while !stop.load(Ordering::Relaxed) {
                let frame = match camera.next_frame(Duration::from_millis(500)) {
                    Ok(frame) => frame,
                    Err(error) => {
                        if !stop.load(Ordering::Relaxed) {
                            latest.request((), move |_| Err(error));
                        }
                        return;
                    }
                };
                preview.set(frame.width, frame.height, frame.rgba.clone());
                started.store(true, Ordering::Relaxed);

                if last_decode.elapsed() >= Duration::from_millis(120) {
                    last_decode = Instant::now();
                    if let Ok(text) =
                        crate::qr::decode_rgba(frame.width, frame.height, &frame.rgba)
                    {
                        latest.request((), move |_| Ok(text));
                        return;
                    }
                }
            }
            // The device drops here, releasing the camera for the next scan.
        });
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
mod desktop;
#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
use desktop as platform;

#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "ios")]
use ios as platform;

#[cfg(not(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "ios"
)))]
mod unsupported;
#[cfg(not(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "ios"
)))]
use unsupported as platform;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_keys_are_stable_and_distinct() {
        assert_eq!(Error::Unsupported.key(), "scan.no_camera");
        assert_eq!(Error::NotFound.key(), "scan.no_camera");
        assert_eq!(Error::Busy.key(), "scan.camera_busy");
        assert_eq!(Error::Frame.key(), "scan.camera_frame");
    }

    /// Enumeration must never panic on a machine with no camera or no backend.
    #[test]
    fn enumeration_never_panics() {
        let _ = available();
        #[cfg(not(any(
            target_os = "linux",
            target_os = "windows",
            target_os = "macos",
            target_os = "ios"
        )))]
        assert!(matches!(open(), Err(Error::Unsupported)));
    }
}