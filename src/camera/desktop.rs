//! Desktop capture through nokhwa: V4L2 on Linux, MediaFoundation on Windows and
//! AVFoundation on macOS. nokhwa's blocking `frame()` runs on the scan thread.

use super::{Camera, Error, Frame};
use nokhwa::pixel_format::RgbAFormat;
use nokhwa::utils::{
    ApiBackend, CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType,
    Resolution,
};
use nokhwa::Camera as NokhwaDevice;
use std::time::Duration;

/// 720p is plenty for a QR symbol and keeps per-frame RGBA (~3.7 MB) and decode time low.
/// `Closest` lets the device pick its nearest supported format instead of failing an exact
/// match that many webcams do not offer.
fn requested() -> RequestedFormat<'static> {
    RequestedFormat::new::<RgbAFormat>(RequestedFormatType::Closest(CameraFormat::new(
        Resolution::new(1280, 720),
        FrameFormat::MJPEG,
        30,
    )))
}

/// Every enumerated device index. Enumeration order is not a usability signal: Linux can
/// list a virtual or unplugged node first while a later real device works, so callers try
/// each index rather than trusting the first.
fn candidate_indices() -> Result<Vec<CameraIndex>, Error> {
    let backend = nokhwa::native_api_backend().unwrap_or(ApiBackend::Auto);
    let devices = nokhwa::query(backend).map_err(|_| Error::Busy)?;
    if devices.is_empty() {
        return Err(Error::NotFound);
    }
    Ok(devices.into_iter().map(|device| device.index().clone()).collect())
}

pub fn available() -> bool {
    // Opening here would grab the device twice; enumeration is enough for the screen to
    // decide whether a retry is meaningful. `open` does the real negotiation.
    candidate_indices().is_ok()
}

pub fn open() -> Result<Box<dyn Camera>, Error> {
    let indices = candidate_indices()?;
    let mut last_error = Error::NotFound;
    for index in indices {
        match NokhwaDevice::new(index, requested())
            .and_then(|mut camera| camera.open_stream().map(|_| camera))
        {
            Ok(camera) => return Ok(Box::new(NokhwaCamera { camera })),
            Err(_) => last_error = Error::Busy, // busy or unusable; try the next device
        }
    }
    Err(last_error)
}

struct NokhwaCamera {
    camera: NokhwaDevice,
}

impl Camera for NokhwaCamera {
    fn next_frame(&mut self, _timeout: Duration) -> Result<Frame, Error> {
        // nokhwa's native backend blocks until the next frame; the scan loop owns its own
        // thread so that blocking never touches the UI.
        let buffer = self.camera.frame().map_err(|_| Error::Frame)?;
        let (width, height) = (buffer.resolution().width_x, buffer.resolution().height_y);
        let image = buffer
            .decode_image::<RgbAFormat>()
            .map_err(|_| Error::Frame)?;
        Ok(Frame {
            width,
            height,
            rgba: image.into_raw(),
        })
    }
}