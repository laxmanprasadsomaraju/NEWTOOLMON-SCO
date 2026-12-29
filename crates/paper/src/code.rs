//! A square code a phone can read, as one small picture for every kind of file.
use crate::{Error, Result};
use image::{GrayImage, ImageFormat, Luma};
use qrcodegen::{QrCode, QrCodeEcc, QrSegment, Version};

/// Payment apps read it with a medium reserve against dirt and up to version 13, so nothing larger is made.
pub fn code_png(text: &str) -> Result<Vec<u8>> {
    let q = QrCode::encode_segments_advanced(&[QrSegment::make_bytes(text.as_bytes())], QrCodeEcc::Medium, Version::new(1), Version::new(13), None, false).map_err(|_| Error::TooLarge("that is too much for a code"))?;
    // Four empty squares around it, without which many readers find nothing.
    let (dot, side) = (6, q.size() + 8); let at = |v: u32| (v / dot) as i32 - 4;
    let img = GrayImage::from_fn(side as u32 * dot, side as u32 * dot, |x, y| Luma([if q.get_module(at(x), at(y)) { 0 } else { 255 }]));
    let mut out = std::io::Cursor::new(vec![]); img.write_to(&mut out, ImageFormat::Png).map_err(|e| Error::Render(e.to_string()))?; Ok(out.into_inner())
}
