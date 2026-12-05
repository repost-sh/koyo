//! The ways that keep to `IOSurfaces`: scaled on the GPU, by `VideoToolbox`'s transfer session or
//! Metal Performance Shaders, then kept as they come out or compressed by `VideoToolbox`'s JPEG
//! or HEVC, and decompressed into a buffer GPUI paints as it is.

use anyhow::{Context as _, Result};
use objc2_core_foundation::CFRetained;
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::CVPixelBuffer;

use super::{Pipeline, QUALITY, Source};
use crate::pictures::clock;
use crate::pictures::frame::{Frame, Size};
use crate::pictures::metal::{self, Filter};
use crate::pictures::vt::{self, Codec, Decoder, Encoder};

/// A scaler on the GPU, from one `IOSurface` into a new one.
pub enum Gpu {
    /// `VideoToolbox`'s `VTPixelTransferSession`.
    Vt(vt::Scaler),
    Metal(metal::Scaler),
}

impl Gpu {
    pub fn vt() -> Result<Gpu> {
        Ok(Gpu::Vt(vt::Scaler::new()?))
    }

    pub fn metal(filter: Filter) -> Result<Gpu> {
        Ok(Gpu::Metal(metal::Scaler::new(filter)?))
    }

    fn scale(&self, source: &CVPixelBuffer, size: Size) -> Result<CFRetained<CVPixelBuffer>> {
        match self {
            Gpu::Vt(scaler) => scaler.scale(source, size),
            Gpu::Metal(scaler) => scaler.scale(source, size),
        }
    }
}

/// A GPU scaler, then `VideoToolbox`'s JPEG or HEVC: an encoder kept for the size, and a decoder
/// made for each picture shown.
pub struct GpuCodec {
    codec: Codec,
    scaler: Gpu,
    encoder: Option<Encoder>,
    decoder: Decoder,
}

impl GpuCodec {
    pub fn new(scaler: Gpu, codec: Codec) -> GpuCodec {
        GpuCodec {
            codec,
            scaler,
            encoder: None,
            decoder: Decoder::default(),
        }
    }
}

impl Pipeline for GpuCodec {
    type Scaled<'a> = CFRetained<CVPixelBuffer>;
    type Kept = CFRetained<CMSampleBuffer>;
    type Shown = CFRetained<CVPixelBuffer>;

    fn prepare(&mut self, size: Size) -> Result<Vec<String>> {
        let (encoder, took) = clock::time(|| Encoder::new(self.codec, size, QUALITY))?;
        let hardware = encoder.hardware;
        self.encoder = Some(encoder);
        Ok(vec![
            format!(
                "encoder session made in {:.1} ms",
                took.wall.as_secs_f64() * 1000.
            ),
            format!("encoder on the media engine: {}", said(hardware)),
        ])
    }
    fn scale(&mut self, source: &Source, size: Size) -> Result<CFRetained<CVPixelBuffer>> {
        if size == source.frame.size {
            return Ok(source.surface.clone());
        }
        self.scaler.scale(&source.surface, size)
    }
    fn encode(&mut self, scaled: CFRetained<CVPixelBuffer>) -> Result<CFRetained<CMSampleBuffer>> {
        self.encoder
            .as_mut()
            .context("an encoder used before it's made")?
            .encode(&scaled)
    }
    fn decode(&mut self, kept: &CFRetained<CMSampleBuffer>) -> Result<CFRetained<CVPixelBuffer>> {
        self.decoder.decode(kept, false)
    }
    fn bytes(kept: &CFRetained<CMSampleBuffer>) -> usize {
        // SAFETY: a live sample buffer.
        unsafe { kept.total_sample_size() }
    }
    fn pixels(shown: &CFRetained<CVPixelBuffer>) -> Result<Frame> {
        vt::read(shown)
    }
    fn notes(&mut self, kept: &CFRetained<CMSampleBuffer>, runs: usize) -> Result<Vec<String>> {
        let warm = clock::repeat(runs, || self.decoder.decode(kept, true))?;
        Ok(vec![
            format!("decoder on the media engine: {}", said(self.decoder.hardware)),
            format!(
                "decode with a session kept: {:.2} ms, {:.2} ms CPU",
                warm.wall,
                warm.cpu + warm.helpers_cpu
            ),
        ])
    }
}

fn said(hardware: Option<bool>) -> &'static str {
    match hardware {
        Some(true) => "yes",
        Some(false) => "no",
        None => "not said",
    }
}

/// A GPU scaler alone: the picture kept as it comes out, uncompressed on its `IOSurface`, and
/// painted as it is. It's copied even at full width, as a kept picture can't be the renderer's
/// own frame.
pub struct Raw(pub Gpu);

impl Pipeline for Raw {
    type Scaled<'a> = CFRetained<CVPixelBuffer>;
    type Kept = CFRetained<CVPixelBuffer>;
    type Shown = CFRetained<CVPixelBuffer>;

    fn scale(&mut self, source: &Source, size: Size) -> Result<CFRetained<CVPixelBuffer>> {
        self.0.scale(&source.surface, size)
    }
    fn encode(&mut self, scaled: CFRetained<CVPixelBuffer>) -> Result<CFRetained<CVPixelBuffer>> {
        Ok(scaled)
    }
    fn decode(&mut self, kept: &CFRetained<CVPixelBuffer>) -> Result<CFRetained<CVPixelBuffer>> {
        Ok(kept.clone())
    }
    fn bytes(kept: &CFRetained<CVPixelBuffer>) -> usize {
        vt::bytes(kept)
    }
    fn pixels(shown: &CFRetained<CVPixelBuffer>) -> Result<Frame> {
        vt::read(shown)
    }
}
