//! Pictures are decoded once at the door, so a broken one is refused at upload and never stops a signing from finishing.
use crate::{Error, Result, input};
use image::{ImageDecoder, ImageFormat, ImageReader, Limits};
use std::io::Cursor;

const MAX_BYTES: usize = 10_000_000;
const MAX_SIDE: u32 = 10_000;
const MAX_PIXELS: u64 = 40_000_000;

/// Width and height in pixels of a PNG or JPEG that really decodes.
pub fn image_info(bytes: &[u8]) -> Result<(u32, u32)> {
    if bytes.len() > MAX_BYTES { return Err(Error::TooLarge("images may have up to 10 MB")); }
    let bad = || Error::Input("That image can't be read. Use a PNG or JPEG.".into());
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| bad())?;
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) { return input("Use a PNG or JPEG image."); }
    let mut reader = reader;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_PIXELS * 8);
    reader.limits(limits);
    let decoder = reader.into_decoder().map_err(|_| bad())?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 { return Err(bad()); }
    if w > MAX_SIDE || h > MAX_SIDE || w as u64 * h as u64 > MAX_PIXELS { return Err(Error::TooLarge("images may have up to 40 million pixels")); }
    image::DynamicImage::from_decoder(decoder).map_err(|_| bad())?;
    Ok((w, h))
}
