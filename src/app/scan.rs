use super::{model, Screen, State, SendStage};
use crate::scan::{self, ScanEvent};

impl State {
    /// Enter the scanner from the Send form. The form stays in Compose, so backing out keeps
    /// whatever was already typed. Opening the camera is a handler action, never view work.
    pub fn open_scan(&mut self) {
        if self.send.stage != SendStage::Compose {
            return;
        }
        self.scan.reset();
        self.screen = Screen::Scan;
        self.scan.begin(self.camera_allowed);
    }

    /// Retry the camera after a busy/unplugged/frame failure, from the scan screen.
    pub fn retry_scan(&mut self) {
        if self.screen != Screen::Scan {
            return;
        }
        self.scan.begin(self.camera_allowed);
    }

    /// Decode one image chosen through the native picker, off the UI thread.
    pub fn request_scan_image(&mut self, handle: rune::FileHandle) {
        if self.screen == Screen::Scan {
            self.scan.request_image_file(handle);
        }
    }

    /// Decode an image taken from the clipboard, off the UI thread.
    pub fn request_scan_image_bytes(&mut self, bytes: Vec<u8>) {
        if self.screen == Screen::Scan {
            self.scan.request_image_bytes(bytes);
        }
    }

    /// The picker failed to open; keep the scan screen and show the reason.
    pub fn scan_dialog_failed(&mut self) {
        if self.screen == Screen::Scan {
            self.scan.fail("scan.dialog_failed");
        }
    }

    /// A clipboard or picker failure that already has a specific key.
    pub fn scan_fail(&mut self, key: &'static str) {
        if self.screen == Screen::Scan {
            self.scan.fail(key);
        }
    }

    /// Fill the recipient from one decoded payload. The QR text is untrusted: only a plain
    /// address or an Ethereum payment URI's target passes `model::scan_address`, and a
    /// failure stays on the scanner instead of filling a partial address.
    pub fn apply_scan_text(&mut self, text: &str, clock: f64) -> bool {
        let Some(address) = model::scan_address(text) else {
            self.scan.fail("scan.err_address");
            return true;
        };
        self.scan.stop();
        self.send.to = rune::TextEdit::new(address);
        self.send.stage = SendStage::Compose;
        self.screen = Screen::Send;
        self.show_toast("scan.address_filled", clock);
        true
    }

}

impl State {
    pub(super) fn drain_scan(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

        // Scanner: camera frames repaint through `Pixels`; a decoded payload or a camera
        // failure lands through `Latest` and is drained here, on the UI thread.
        if self.screen == Screen::Scan {
            let (visible, event) = self.scan.poll();
            changed |= visible;
            match event {
                Some(ScanEvent::Text(text)) => {
                    changed |= self.apply_scan_text(&text, clock);
                }
                Some(ScanEvent::Error(key)) => {
                    self.scan.fail(key);
                    changed = true;
                }
                None => {}
            }
            if self.screen == Screen::Scan && self.scan.phase == scan::ScanPhase::Starting {
                tx.wake_at(clock + 0.1);
            }
        }
        changed
    }
}
