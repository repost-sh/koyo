//! The ways that scale and compress on the CPU, from the frame's pixels in memory, and keep a
//! file's bytes.

use std::borrow::Cow;

use anyhow::Result;
use fast_image_resize::Resizer;
use image::RgbImage;

use super::{Pipeline, QUALITY, Source};
use crate::pictures::cpu::{self, JPEG_QUALITY, Turbo};
use crate::pictures::frame::{Frame, Size};
use crate::pictures::image_io::{self, Format};

/// The frame itself when it's already `size`, unscaled and uncopied.
fn unscaled(source: &Source, size: Size) -> Option<Cow<'_, Frame>> {
    (size == source.frame.size).then_some(Cow::Borrowed(&source.frame))
}

/// Today's: `image`'s triangle filter and JPEG encoder, and its decoder.
pub struct ImagePipeline;

impl Pipeline for ImagePipeline {
    type Scaled<'a> = RgbImage;
    type Kept = Vec<u8>;
    type Shown = Frame;

    fn scale(&mut self, source: &Source, size: Size) -> Result<RgbImage> {
        cpu::image_scale(&source.frame, size)
    }
    fn encode(&mut self, scaled: RgbImage) -> Result<Vec<u8>> {
        cpu::image_encode(&scaled)
    }
    fn decode(&mut self, kept: &Vec<u8>) -> Result<Frame> {
        cpu::image_decode(kept)
    }
    fn bytes(kept: &Vec<u8>) -> usize {
        kept.len()
    }
    fn pixels(shown: &Frame) -> Result<Frame> {
        Ok(shown.clone())
    }
}

/// `fast_image_resize`, then `jpeg-encoder`, read back by `zune-jpeg`.
#[derive(Default)]
pub struct FirJpegEncoder(Resizer);

impl Pipeline for FirJpegEncoder {
    type Scaled<'a> = Cow<'a, Frame>;
    type Kept = Vec<u8>;
    type Shown = Frame;

    fn scale<'a>(&mut self, source: &'a Source, size: Size) -> Result<Cow<'a, Frame>> {
        match unscaled(source, size) {
            Some(frame) => Ok(frame),
            None => Ok(Cow::Owned(cpu::fir_scale(&mut self.0, &source.frame, size)?)),
        }
    }
    fn encode(&mut self, scaled: Cow<'_, Frame>) -> Result<Vec<u8>> {
        cpu::jpeg_encoder_encode(&scaled)
    }
    fn decode(&mut self, kept: &Vec<u8>) -> Result<Frame> {
        cpu::zune_decode(kept)
    }
    fn bytes(kept: &Vec<u8>) -> usize {
        kept.len()
    }
    fn pixels(shown: &Frame) -> Result<Frame> {
        Ok(shown.clone())
    }
}

/// libjpeg-turbo after `fast_image_resize` or vImage.
pub struct CpuTurbo {
    fir: Option<Resizer>,
    turbo: Turbo,
}

impl CpuTurbo {
    pub fn new(fir: bool) -> Result<CpuTurbo> {
        Ok(CpuTurbo {
            fir: fir.then(Resizer::new),
            turbo: Turbo::new(JPEG_QUALITY)?,
        })
    }
}

impl Pipeline for CpuTurbo {
    type Scaled<'a> = Cow<'a, Frame>;
    type Kept = Vec<u8>;
    type Shown = Frame;

    fn scale<'a>(&mut self, source: &'a Source, size: Size) -> Result<Cow<'a, Frame>> {
        if let Some(frame) = unscaled(source, size) {
            return Ok(frame);
        }
        Ok(Cow::Owned(match &mut self.fir {
            Some(resizer) => cpu::fir_scale(resizer, &source.frame, size)?,
            None => cpu::vimage_scale(&source.frame, size)?,
        }))
    }
    fn encode(&mut self, scaled: Cow<'_, Frame>) -> Result<Vec<u8>> {
        self.turbo.encode(&scaled)
    }
    fn decode(&mut self, kept: &Vec<u8>) -> Result<Frame> {
        self.turbo.decode(kept)
    }
    fn bytes(kept: &Vec<u8>) -> usize {
        kept.len()
    }
    fn pixels(shown: &Frame) -> Result<Frame> {
        Ok(shown.clone())
    }
}

/// vImage, then `ImageIO`, which takes the scaled pixels over as they are. At full width the
/// frame is copied for it instead, in the scale's time.
pub struct ImageIo(pub Format);

impl Pipeline for ImageIo {
    type Scaled<'a> = Frame;
    type Kept = Vec<u8>;
    type Shown = Frame;

    fn scale(&mut self, source: &Source, size: Size) -> Result<Frame> {
        match unscaled(source, size) {
            Some(frame) => Ok(frame.into_owned()),
            None => cpu::vimage_scale(&source.frame, size),
        }
    }
    fn encode(&mut self, scaled: Frame) -> Result<Vec<u8>> {
        image_io::encode(scaled, self.0, QUALITY)
    }
    fn decode(&mut self, kept: &Vec<u8>) -> Result<Frame> {
        image_io::decode(kept)
    }
    fn bytes(kept: &Vec<u8>) -> usize {
        kept.len()
    }
    fn pixels(shown: &Frame) -> Result<Frame> {
        Ok(shown.clone())
    }
}
