//! State for one live camera or image QR scan.
//!
//! `Pixels` is shared with the capture thread: `Pixels::set` may be called off-thread and
//! wakes only the windows showing it. Decoded text and camera failures travel through
//! `Latest`, so they land in `poll` on the UI thread; nothing here mutates app state from a
//! worker. The screen is entered from the Send form and only ever fills the recipient field;
//! the payload itself is untrusted and is parsed by `model::scan_address`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::{Latest, Pixels, Waker};

use crate::camera;

/// Lifecycle of one scan session. `Idle` means no capture thread is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanPhase {
    Idle,
    /// The capture thread is starting or waiting for its first frame.
    Starting,
    /// Frames are arriving; the decoder has not found a symbol yet.
    Live,
    /// A picked image is being decoded off-thread.
    Reading,
    /// A symbol was recognised; the screen is about to hand it off.
    Found,
    /// No camera, a camera failure or an unreadable image. The value is an i18n key.
    Error(&'static str),
}

impl ScanPhase {
    /// The notice key carried by a failure, when there is one. Reading the field through a
    /// method keeps the view independent of the enum's exact shape.
    pub fn error_key(self) -> Option<&'static str> {
        if let Self::Error(key) = self {
            Some(key)
        } else {
            None
        }
    }
}

/// What `poll` hands back to the state machine.
pub enum ScanEvent {
    Text(String),
    Error(&'static str),
}

pub struct ScanState {
    pub phase: ScanPhase,
    /// The live preview; painted with `El::pixels_fit`.
    pub preview: Pixels,
    camera: Arc<Latest<Result<String, camera::Error>>>,
    image: Arc<Latest<Result<String, &'static str>>>,
    stop: Arc<AtomicBool>,
    started: Arc<AtomicBool>,
    /// Whether the last `begin` found a camera the user may retry.
    camera_ready: bool,
    waker: Option<Waker>,
}

impl Default for ScanState {
    fn default() -> Self {
        Self {
            phase: ScanPhase::Idle,
            preview: Pixels::new(),
            camera: Arc::new(Latest::default()),
            image: Arc::new(Latest::default()),
            stop: Arc::new(AtomicBool::new(false)),
            started: Arc::new(AtomicBool::new(false)),
            camera_ready: false,
            waker: None,
        }
    }
}

impl ScanState {
    /// Installed by `AppSpec::setup`, so a decode that finishes off-thread wakes the window.
    pub fn set_waker(&mut self, waker: Waker) {
        self.waker = Some(waker);
        self.apply_waker();
    }

    fn apply_waker(&self) {
        if let Some(waker) = &self.waker {
            self.camera.set_waker(waker.clone());
            self.image.set_waker(waker.clone());
        }
    }

    fn fresh_camera(&mut self) {
        self.camera = Arc::new(Latest::default());
        self.apply_waker();
    }

    fn fresh_image(&mut self) {
        self.image = Arc::new(Latest::default());
        self.apply_waker();
    }

    /// Clear every previous result before a new screen entry. The old capture loop keeps its
    /// own flag and latches, so a late frame from it can never reach this session.
    pub fn reset(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.fresh_camera();
        self.fresh_image();
        self.phase = ScanPhase::Idle;
        self.camera_ready = false;
    }

    /// Open the camera. Called from a handler after entering the scan screen, never in view.
    /// `allowed` is false in headless runs and tests, so a scene press never opens a device.
    pub fn begin(&mut self, allowed: bool) {
        self.reset();
        // A fresh flag: the previous loop's flag stays true, so it cannot see this session's
        // false and keep running beside the new one.
        self.stop = Arc::new(AtomicBool::new(false));
        self.started = Arc::new(AtomicBool::new(false));

        if !allowed || !camera::available() {
            self.phase = ScanPhase::Error("scan.no_camera");
            return;
        }
        self.camera_ready = true;
        self.phase = ScanPhase::Starting;
        camera::spawn(
            self.preview.clone(),
            self.camera.clone(),
            self.stop.clone(),
            self.started.clone(),
        );
    }

    /// Stop any capture in flight without discarding the visible error. Safe to call on every
    /// navigation path; a loop that notices the flag releases the device on its own thread.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.phase = ScanPhase::Idle;
    }

    /// Stop the camera before an image decode; the still image does not need the device.
    fn stop_camera(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if matches!(self.phase, ScanPhase::Starting | ScanPhase::Live) {
            self.phase = ScanPhase::Idle;
        }
    }

    /// Show a specific failure and stop capture. The image picker stays available.
    pub fn fail(&mut self, key: &'static str) {
        self.stop_camera();
        self.phase = ScanPhase::Error(key);
    }

    /// Whether the retry button is meaningful: a device was present and allowed, but opening
    /// or streaming it failed. A target with no backend never offers a dead retry.
    pub fn can_retry(&self) -> bool {
        self.camera_ready && matches!(self.phase, ScanPhase::Error(_))
    }

    /// Decode a picked image file off the UI thread. The dialog answer itself never reads the
    /// file; `Latest` does that on its worker.
    pub fn request_image_file(&mut self, handle: rune::FileHandle) {
        self.stop_camera();
        self.fresh_image();
        self.phase = ScanPhase::Reading;
        self.image.request(handle, move |handle| {
            if handle
                .size()
                .is_some_and(|size| size > crate::qr::MAX_IMAGE_BYTES as u64)
            {
                return Err("scan.err_image");
            }
            let bytes = handle.read_bytes().map_err(|_| "scan.err_image")?;
            crate::qr::decode_bytes(&bytes).map_err(|error| error.key())
        });
    }

    /// Decode clipboard PNG bytes off the UI thread.
    pub fn request_image_bytes(&mut self, bytes: Vec<u8>) {
        self.stop_camera();
        self.fresh_image();
        self.phase = ScanPhase::Reading;
        self.image.request(bytes, |bytes| {
            crate::qr::decode_bytes(&bytes).map_err(|error| error.key())
        });
    }

    /// Drain the off-thread answers. Returns whether something visible changed and, at most,
    /// the one event the state machine must act on.
    pub fn poll(&mut self) -> (bool, Option<ScanEvent>) {
        let mut changed = false;
        if self.phase == ScanPhase::Starting && self.started.load(Ordering::Relaxed) {
            self.phase = ScanPhase::Live;
            changed = true;
        }
        if let Some(result) = self.image.take() {
            let event = match result {
                Ok(text) => {
                    self.phase = ScanPhase::Found;
                    ScanEvent::Text(text)
                }
                Err(key) => {
                    self.phase = ScanPhase::Error(key);
                    ScanEvent::Error(key)
                }
            };
            return (true, Some(event));
        }
        if let Some(result) = self.camera.take() {
            let event = match result {
                Ok(text) => {
                    self.phase = ScanPhase::Found;
                    ScanEvent::Text(text)
                }
                Err(error) => {
                    let key = error.key();
                    self.phase = ScanPhase::Error(key);
                    ScanEvent::Error(key)
                }
            };
            return (true, Some(event));
        }
        (changed, None)
    }
}