//! What today's picture costs before any of it is kept: the engine's own picture of the page,
//! as `Page.captureScreenshot` hands it over (a JPEG of the page's whole size at quality 70,
//! from libjpeg-turbo as Chrome's own encoder, in base64), and the stand-in's work on it
//! (`koyo::browser::stand_in::shrink`): base64 decoded, the JPEG decoded by `image`, made 720
//! wide and kept as a JPEG of quality 80. The engine's encode and the trip over IPC
//! happen in the browser's processes and aren't here.

use std::io::Cursor;

use anyhow::Result;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use image::ImageFormat;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use serde::Serialize;

use super::clock::{Median, repeat};
use super::cpu::{self, Turbo};
use super::page::Page;

/// The engine's JPEG quality, and the stand-in's width.
const ENGINE_QUALITY: u8 = 70;
const WIDEST: u32 = 720;

#[derive(Serialize)]
pub struct Capture {
    pub page: String,
    /// The engine's JPEG, and its base64 as the IPC carries it.
    pub jpeg_bytes: usize,
    pub base64_bytes: usize,
    pub base64_decode: Median,
    /// The engine's JPEG decoded to pixels by each decoder: `image` (today's), libjpeg-turbo
    /// and `zune-jpeg`, the last two blue first.
    pub decode_image: Median,
    pub decode_turbojpeg: Median,
    pub decode_zune: Median,
    /// The whole of today's `shrink`, base64 to a kept JPEG 720 wide.
    pub shrink_today: Median,
    pub shrink_today_bytes: usize,
}

pub fn measure(page: &Page, runs: usize) -> Result<Capture> {
    let mut turbo = Turbo::new(ENGINE_QUALITY)?;
    let jpeg = turbo.encode(&page.frame)?;
    let base64 = STANDARD.encode(&jpeg);
    let base64_decode = repeat(runs, || Ok(STANDARD.decode(&base64)?))?;
    let decode_image = repeat(runs, || {
        Ok(image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg)?)
    })?;
    let decode_turbojpeg = repeat(runs, || turbo.decode(&jpeg))?;
    let decode_zune = repeat(runs, || cpu::zune_decode(&jpeg))?;
    let shrink_today = repeat(runs, || shrink(&base64))?;
    Ok(Capture {
        page: page.name(),
        jpeg_bytes: jpeg.len(),
        base64_bytes: base64.len(),
        base64_decode,
        decode_image,
        decode_turbojpeg,
        decode_zune,
        shrink_today,
        shrink_today_bytes: shrink(&base64)?.len(),
    })
}

/// The stand-in's `shrink`, as it is.
fn shrink(base64: &str) -> Result<Vec<u8>> {
    let bytes = STANDARD.decode(base64)?;
    let image = image::load_from_memory_with_format(&bytes, ImageFormat::Jpeg)?;
    let height = (u64::from(image.height()) * u64::from(WIDEST) / u64::from(image.width().max(1)))
        .max(1);
    let small = image
        .resize_exact(WIDEST, u32::try_from(height)?, FilterType::Triangle)
        .into_rgb8();
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut Cursor::new(&mut jpeg), cpu::JPEG_QUALITY)
        .encode_image(&small)?;
    Ok(jpeg)
}
