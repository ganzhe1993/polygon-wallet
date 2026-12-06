//! Live camera capture on iOS through AVFoundation.
//!
//! nokhwa's macOS bindings do not compile for the iOS SDK, so this backend talks to
//! AVFoundation directly. Its capture pipeline is callback-driven, so the blocking `Camera`
//! contract is bridged with a one-slot channel: the video-data delegate copies each sample
//! buffer into RGBA and the scan thread drains it. Everything runs on the dedicated capture
//! thread that `spawn` creates; the delegate runs on its own serial queue.
//!
//! The crate denies unsafe code everywhere else. This is a documented platform island: objc2
//! exposes every Objective-C call as unsafe and the AVFoundation pointer work is audited in
//! the comments below.
#![allow(unsafe_code)]

use super::{Camera, Error, Frame};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
#[allow(deprecated)]
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput,
    AVCaptureOutput, AVCaptureSession, AVCaptureSessionPreset1280x720, AVCaptureVideoDataOutput,
    AVCaptureVideoDataOutputSampleBufferDelegate, AVCaptureVideoOrientation, AVMediaType,
    AVMediaTypeVideo,
};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSAutoreleasePool, NSDictionary, NSNumber, NSString};

/// The permission sheet is user-driven; wait long enough for a slow answer without parking
/// the capture thread forever.
const PERMISSION_TIMEOUT: Duration = Duration::from_secs(60);

fn video_media() -> Result<&'static AVMediaType, Error> {
    // SAFETY: AVMediaTypeVideo is a framework constant linked into every iOS build.
    unsafe { AVMediaTypeVideo }.ok_or(Error::Unsupported)
}

pub fn available() -> bool {
    let Ok(media) = video_media() else {
        return false;
    };
    // A denied permission still means the device exists: `open` reports that as busy
    // instead of claiming there is no camera.
    // SAFETY: asking for the default device neither prompts nor opens a stream.
    unsafe { AVCaptureDevice::defaultDeviceWithMediaType(media).is_some() }
}

fn request_access(media: &AVMediaType) -> Result<(), Error> {
    // SAFETY: a framework media-type constant and a class method; the status is a plain enum.
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(media) } {
        AVAuthorizationStatus::Authorized => Ok(()),
        AVAuthorizationStatus::NotDetermined => {
            let (sender, receiver) = std::sync::mpsc::channel();
            let reply = RcBlock::new(move |granted: Bool| {
                // The receiver may be gone after the timeout; that is not an error.
                let _ = sender.send(granted.as_bool());
            });
            // SAFETY: the block matches `void (^)(BOOL)` and stays alive for the call.
            unsafe {
                AVCaptureDevice::requestAccessForMediaType_completionHandler(media, &reply);
            }
            match receiver.recv_timeout(PERMISSION_TIMEOUT) {
                Ok(true) => Ok(()),
                _ => Err(Error::Busy),
            }
        }
        _ => Err(Error::Busy),
    }
}

pub fn open() -> Result<Box<dyn Camera>, Error> {
    // The capture thread has no run loop, so setup needs its own autorelease pool. It is
    // drained when this function returns; every object the session needs is retained.
    // SAFETY: NSAutoreleasePool::new initializes a fresh pool on this thread.
    let _pool = unsafe { NSAutoreleasePool::new() };

    let media = video_media()?;
    request_access(media)?;

    // SAFETY: every call below is the documented AVFoundation setup sequence; each object
    // stays retained by IosCamera for as long as the session runs.
    unsafe {
        let device = AVCaptureDevice::defaultDeviceWithMediaType(media).ok_or(Error::NotFound)?;
        let input =
            AVCaptureDeviceInput::deviceInputWithDevice_error(&device).map_err(|_| Error::Busy)?;

        let session = AVCaptureSession::new();
        let output = AVCaptureVideoDataOutput::new();
        let (sender, frames) = sync_channel(1);
        let delegate = FrameDelegate::new(sender);
        // AVFoundation delivers delegate callbacks in order only on a serial queue.
        let queue = DispatchQueue::new("dev.polygon.wallet.qr-camera", DispatchQueueAttr::SERIAL);

        session.beginConfiguration();
        if session.canSetSessionPreset(AVCaptureSessionPreset1280x720) {
            session.setSessionPreset(AVCaptureSessionPreset1280x720);
        }
        if !session.canAddInput(&input) {
            session.commitConfiguration();
            return Err(Error::Busy);
        }
        session.addInput(&input);

        // kCVPixelBufferPixelFormatTypeKey's documented string value. BGRA is the one
        // uncompressed format every iPhone camera delivers, and the copy below expects it.
        let key = NSString::from_str("PixelFormatType");
        let value = NSNumber::numberWithUnsignedInt(kCVPixelFormatType_32BGRA);
        let settings =
            NSDictionary::<NSString, AnyObject>::from_retained_objects(&[&*key], &[value.into()]);
        output.setVideoSettings(Some(&settings));
        output.setAlwaysDiscardsLateVideoFrames(true);
        if !session.canAddOutput(&output) {
            session.commitConfiguration();
            return Err(Error::Busy);
        }
        session.addOutput(&output);

        // The sensor is landscape. Rotate the buffers so the preview and decoder see an
        // upright frame. `videoOrientation` is deprecated in favour of `videoRotationAngle`
        // (iOS 17), but this app targets iOS 15 and the newer selector would be unknown there.
        if let Some(connection) = output.connectionWithMediaType(media) {
            #[allow(deprecated)]
            if connection.isVideoOrientationSupported() {
                #[allow(deprecated)]
                connection.setVideoOrientation(AVCaptureVideoOrientation::Portrait);
            }
        }

        output.setSampleBufferDelegate_queue(
            Some(ProtocolObject::from_ref(&*delegate)),
            Some(&queue),
        );
        session.commitConfiguration();
        // Blocks until the pipeline is running; the scan loop already owns its thread.
        session.startRunning();

        Ok(Box::new(IosCamera {
            session,
            _output: output,
            _delegate: delegate,
            _queue: queue,
            frames,
        }) as Box<dyn Camera>)
    }
}

struct IosCamera {
    session: Retained<AVCaptureSession>,
    /// The delegate and queue are weak references on the output, so the camera owns them.
    _output: Retained<AVCaptureVideoDataOutput>,
    _delegate: Retained<FrameDelegate>,
    _queue: DispatchRetained<DispatchQueue>,
    frames: Receiver<Frame>,
}

impl Camera for IosCamera {
    fn next_frame(&mut self, timeout: Duration) -> Result<Frame, Error> {
        self.frames.recv_timeout(timeout).map_err(|_| Error::Frame)
    }
}

impl Drop for IosCamera {
    fn drop(&mut self) {
        // Called on the capture thread; stopping blocks briefly and releases the device
        // before the next scan can open it.
        // SAFETY: the session was started by open and is retained by this struct.
        unsafe { self.session.stopRunning() };
    }
}

struct FrameDelegateIvars {
    frames: SyncSender<Frame>,
}

define_class!(
    /// Receives sample buffers on the capture queue and forwards them as RGBA frames.
    #[unsafe(super(NSObject))]
    #[ivars = FrameDelegateIvars]
    struct FrameDelegate;

    unsafe impl NSObjectProtocol for FrameDelegate {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for FrameDelegate {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn capture_output(
            &self,
            _output: &AVCaptureOutput,
            sample_buffer: &CMSampleBuffer,
            _connection: &AVCaptureConnection,
        ) {
            if let Some(frame) = copy_frame(sample_buffer) {
                // One slot: if the scan loop is still decoding, drop this frame instead of
                // letting a queue grow while the camera keeps producing them.
                let _ = self.ivars().frames.try_send(frame);
            }
        }
    }
);

impl FrameDelegate {
    fn new(frames: SyncSender<Frame>) -> Retained<Self> {
        let this = Self::alloc();
        let this = this.set_ivars(FrameDelegateIvars { frames });
        // SAFETY: NSObject's init initializes a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

/// Copy one BGRA pixel buffer into straight-alpha RGBA, row by row: the buffer stride is
/// usually wider than the image, so a single contiguous copy would shear the picture.
fn copy_frame(sample_buffer: &CMSampleBuffer) -> Option<Frame> {
    // SAFETY: the callback hands us a valid sample buffer for the duration of the call.
    let pixel_buffer = unsafe { sample_buffer.image_buffer() }?;
    let pixel_buffer: &CVPixelBuffer = &pixel_buffer;
    if CVPixelBufferGetPixelFormatType(pixel_buffer) != kCVPixelFormatType_32BGRA {
        return None;
    }
    let width = CVPixelBufferGetWidth(pixel_buffer);
    let height = CVPixelBufferGetHeight(pixel_buffer);
    let stride = CVPixelBufferGetBytesPerRow(pixel_buffer);
    if width == 0 || height == 0 || stride < width.checked_mul(4)? {
        return None;
    }
    let len = width.checked_mul(height)?.checked_mul(4)?;
    // SAFETY: a read-only lock; the unlock below is unconditional and uses the same flags.
    if unsafe { CVPixelBufferLockBaseAddress(pixel_buffer, CVPixelBufferLockFlags::ReadOnly) } != 0 {
        return None;
    }
    let base = CVPixelBufferGetBaseAddress(pixel_buffer) as *const u8;
    let mut rgba = vec![0u8; len];
    if !base.is_null() {
        for y in 0..height {
            for x in 0..width {
                // SAFETY: every row is `stride` bytes and `x * 4 + 3 < stride`, so these
                // four reads stay inside the locked buffer.
                unsafe {
                    let src = base.add(y * stride + x * 4);
                    let dst = (y * width + x) * 4;
                    rgba[dst] = *src.add(2);
                    rgba[dst + 1] = *src.add(1);
                    rgba[dst + 2] = *src;
                    rgba[dst + 3] = *src.add(3);
                }
            }
        }
    }
    // SAFETY: matches the lock above; the copy is finished.
    unsafe {
        CVPixelBufferUnlockBaseAddress(pixel_buffer, CVPixelBufferLockFlags::ReadOnly);
    }
    Some(Frame {
        width: width as u32,
        height: height as u32,
        rgba,
    })
}