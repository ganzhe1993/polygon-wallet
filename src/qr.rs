//! Offline QR codec for the send-address scanner.
//!
//! The camera and the image picker both hand raw pixels or PNG/JPEG bytes here; this module
//! only turns a symbol into text. It never reads a wallet key, opens a file or trusts the
//! payload: `model::scan_address` is the strict parser that decides whether the text is an
//! address. Size guards keep a hostile image from allocating an unbounded luma buffer.

use std::io::Cursor;

/// The clipboard and picker path accepts a normal screenshot or photo, not a raw scan.
pub const MAX_IMAGE_BYTES: usize = 8 << 20;
/// 4000 px per side and 16 MP bound the luma buffer; a 4K screenshot still fits.
const MAX_DIMENSION: u32 = 4000;
const MAX_PIXELS: u64 = 16_000_000;
const MAX_TEXT_LEN: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Empty,
    TooBig,
    Unreadable,
    BadDims,
    TooManyPixels,
    NotFound,
    DecodeFailed,
    NoText,
    TooLong,
}

impl Error {
    /// The notice shown on the scan screen. Every unreadable-image failure shares one
    /// sentence; a readable image without a QR symbol gets the more specific wording.
    pub fn key(self) -> &'static str {
        match self {
            Self::Empty | Self::TooBig | Self::Unreadable | Self::BadDims | Self::TooManyPixels => {
                "scan.err_image"
            }
            Self::NotFound | Self::DecodeFailed | Self::NoText | Self::TooLong => "scan.err_no_qr",
        }
    }
}

/// Decode PNG/JPEG bytes holding one QR symbol into its text.
pub fn decode_bytes(data: &[u8]) -> Result<String, Error> {
    if data.is_empty() {
        return Err(Error::Empty);
    }
    if data.len() > MAX_IMAGE_BYTES {
        return Err(Error::TooBig);
    }
    let reader = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|_| Error::Unreadable)?;
    match reader.format() {
        Some(image::ImageFormat::Png) | Some(image::ImageFormat::Jpeg) => {}
        _ => return Err(Error::Unreadable),
    }
    let (width, height) = reader.into_dimensions().map_err(|_| Error::Unreadable)?;
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(Error::BadDims);
    }
    if (width as u64) * (height as u64) > MAX_PIXELS {
        return Err(Error::TooManyPixels);
    }
    let image = image::load_from_memory(data).map_err(|_| Error::Unreadable)?;
    decode_gray(&image.to_luma8())
}

/// Decode a straight-alpha RGBA8 camera frame, rows top-to-bottom.
pub fn decode_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<String, Error> {
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(Error::BadDims);
    }
    if (width as u64) * (height as u64) > MAX_PIXELS {
        return Err(Error::TooManyPixels);
    }
    if rgba.len() != width as usize * height as usize * 4 {
        return Err(Error::Unreadable);
    }
    let image = image::RgbaImage::from_raw(width, height, rgba.to_vec()).ok_or(Error::Unreadable)?;
    decode_gray(&image::DynamicImage::ImageRgba8(image).to_luma8())
}

/// `TryHarder` covers a photographed or rescaled screen, and `AlsoInverted` retries a
/// white-on-black symbol only after the ordinary pass failed.
fn decode_gray(gray: &image::GrayImage) -> Result<String, Error> {
    use rxing::common::HybridBinarizer;
    use rxing::{BarcodeFormat, BinaryBitmap, DecodeHints, Exceptions, MultiFormatReader, Reader};

    let (width, height) = gray.dimensions();
    let source = rxing::Luma8LuminanceSource::new(gray.as_raw().clone(), width, height)
        .map_err(|_| Error::Unreadable)?;
    let mut bitmap = BinaryBitmap::new(HybridBinarizer::new(source));
    let hints = DecodeHints {
        TryHarder: Some(true),
        AlsoInverted: Some(true),
        PossibleFormats: Some(std::collections::HashSet::from([BarcodeFormat::QR_CODE])),
        ..Default::default()
    };
    let mut reader = MultiFormatReader::default();
    let result = match reader.decode_with_hints(&mut bitmap, &hints) {
        Ok(result) => result,
        Err(Exceptions::NotFoundException(_)) => return Err(Error::NotFound),
        Err(_) => return Err(Error::DecodeFailed),
    };
    let text = result.getText().trim().to_string();
    if text.is_empty() {
        return Err(Error::NoText);
    }
    if text.len() > MAX_TEXT_LEN {
        return Err(Error::TooLong);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A crisp synthetic symbol, so the decoder is tested without committing a fixture image.
    fn qr_rgba(text: &str) -> (u32, u32, Vec<u8>) {
        use qrcodegen::{QrCode, QrCodeEcc};

        let code = QrCode::encode_text(text, QrCodeEcc::Low).expect("small test payload");
        let modules = code.size() as u32;
        let scale = 8u32;
        let margin = 4u32;
        let side = (modules + margin * 2) * scale;
        let mut rgba = vec![255u8; (side * side * 4) as usize];
        for y in 0..modules {
            for x in 0..modules {
                if !code.get_module(x as i32, y as i32) {
                    continue;
                }
                let px0 = (x + margin) * scale;
                let py0 = (y + margin) * scale;
                for py in py0..py0 + scale {
                    for px in px0..px0 + scale {
                        let at = ((py * side + px) * 4) as usize;
                        rgba[at..at + 3].fill(0);
                    }
                }
            }
        }
        (side, side, rgba)
    }

    #[test]
    fn a_camera_frame_decodes_to_its_text() {
        let (width, height, rgba) = qr_rgba("ethereum:0x0000000000000000000000000000000000000002@137");
        assert_eq!(
            decode_rgba(width, height, &rgba).unwrap(),
            "ethereum:0x0000000000000000000000000000000000000002@137"
        );
    }

    #[test]
    fn a_png_holding_a_qr_decodes_too() {
        let (width, height, rgba) = qr_rgba("0x0000000000000000000000000000000000000002");
        let image = image::RgbaImage::from_raw(width, height, rgba).unwrap();
        let mut png = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        assert_eq!(
            decode_bytes(&png).unwrap(),
            "0x0000000000000000000000000000000000000002"
        );
    }

    #[test]
    fn a_blank_image_reports_no_symbol() {
        let rgba = vec![255u8; 64 * 64 * 4];
        assert_eq!(decode_rgba(64, 64, &rgba), Err(Error::NotFound));
    }

    #[test]
    fn size_and_shape_guards_refuse_early() {
        assert_eq!(decode_bytes(&[]), Err(Error::Empty));
        assert_eq!(decode_rgba(0, 10, &[]), Err(Error::BadDims));
        assert_eq!(decode_rgba(10, 10, &[0; 4]), Err(Error::Unreadable));
    }
}