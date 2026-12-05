//! Each way a picture can be taken, kept and shown again: a scaler, an encoder and a decoder,
//! run one after another on the same frame, each stage timed apart. The stages are what a tab
//! in sight pays a few times a second (scale, encode) and what a tab coming back pays on its
//! first frame (decode, to pixels or a buffer GPUI paints as they are).

mod on_cpu;
mod on_gpu;

use anyhow::{Context as _, Result};
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;
use serde::Serialize;

use self::on_cpu::{CpuTurbo, FirJpegEncoder, ImageIo, ImagePipeline};
use self::on_gpu::{Gpu, GpuCodec, Raw};
use super::clock::{self, Median, Took};
use super::frame::{Frame, Size};
use super::image_io::Format;
use super::metal::Filter;
use super::quality::{self, Quality};
use super::vt::Codec;

/// The quality every lossy codec is asked for, on its own scale from 0 to 1: the JPEGs' 80.
pub const QUALITY: f64 = 0.8;

/// The frame a picture is taken of: its pixels in memory for the ways that run on the CPU, and
/// the same pixels on an `IOSurface`, as the renderer would copy them out of a frame, for the
/// GPU and `VideoToolbox`.
pub struct Source {
    pub frame: Frame,
    pub surface: CFRetained<CVPixelBuffer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Image,
    FirJpegEncoder,
    FirTurbo,
    VimageTurbo,
    VimageImageIoJpeg,
    VimageImageIoHeic,
    VtJpeg,
    VtHevc,
    VtRaw,
    MpsBilinearRaw,
    MpsLanczosRaw,
    MpsLanczosVtJpeg,
    MpsLanczosVtHevc,
}

impl Kind {
    pub const ALL: [Kind; 13] = [
        Kind::Image,
        Kind::FirJpegEncoder,
        Kind::FirTurbo,
        Kind::VimageTurbo,
        Kind::VimageImageIoJpeg,
        Kind::VimageImageIoHeic,
        Kind::VtJpeg,
        Kind::VtHevc,
        Kind::VtRaw,
        Kind::MpsBilinearRaw,
        Kind::MpsLanczosRaw,
        Kind::MpsLanczosVtJpeg,
        Kind::MpsLanczosVtHevc,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Image => "image (today)",
            Kind::FirJpegEncoder => "fir+jpeg-encoder/zune",
            Kind::FirTurbo => "fir+turbojpeg",
            Kind::VimageTurbo => "vimage+turbojpeg",
            Kind::VimageImageIoJpeg => "vimage+imageio-jpeg",
            Kind::VimageImageIoHeic => "vimage+imageio-heic",
            Kind::VtJpeg => "vt-scale+vt-jpeg",
            Kind::VtHevc => "vt-scale+vt-hevc",
            Kind::VtRaw => "vt-scale+raw",
            Kind::MpsBilinearRaw => "mps-bilinear+raw",
            Kind::MpsLanczosRaw => "mps-lanczos+raw",
            Kind::MpsLanczosVtJpeg => "mps-lanczos+vt-jpeg",
            Kind::MpsLanczosVtHevc => "mps-lanczos+vt-hevc",
        }
    }
}

/// One way, one frame, one size: the middle of each stage's times, what's kept, and how close
/// what's shown is to the reference.
#[derive(Serialize)]
pub struct Row {
    pub pipeline: &'static str,
    pub page: String,
    pub width: u32,
    pub height: u32,
    pub runs: usize,
    pub scale: Median,
    pub encode: Median,
    pub decode: Median,
    /// The three stages of one run together.
    pub total: Median,
    pub bytes: usize,
    pub quality: Quality,
    pub notes: Vec<String>,
}

pub(super) trait Pipeline {
    type Scaled<'a>;
    type Kept;
    type Shown;

    /// What's set up once per size, untimed, and said in the notes: a session, say.
    fn prepare(&mut self, _size: Size) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    fn scale<'a>(&mut self, source: &'a Source, size: Size) -> Result<Self::Scaled<'a>>;
    fn encode(&mut self, scaled: Self::Scaled<'_>) -> Result<Self::Kept>;
    fn decode(&mut self, kept: &Self::Kept) -> Result<Self::Shown>;
    fn bytes(kept: &Self::Kept) -> usize;
    /// What's shown, read back as pixels to be compared.
    fn pixels(shown: &Self::Shown) -> Result<Frame>;
    /// Anything else worth knowing once the runs are done.
    fn notes(&mut self, _kept: &Self::Kept, _runs: usize) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
}

/// `kind` run `runs` times, after a few untimed, on `source` made `size`.
pub fn measure(
    kind: Kind,
    source: &Source,
    size: Size,
    reference: &Frame,
    runs: usize,
) -> Result<Row> {
    let lanczos = || Gpu::metal(Filter::Lanczos);
    let mut row = match kind {
        Kind::Image => run(ImagePipeline, source, size, reference, runs),
        Kind::FirJpegEncoder => run(FirJpegEncoder::default(), source, size, reference, runs),
        Kind::FirTurbo => run(CpuTurbo::new(true)?, source, size, reference, runs),
        Kind::VimageTurbo => run(CpuTurbo::new(false)?, source, size, reference, runs),
        Kind::VimageImageIoJpeg => run(ImageIo(Format::Jpeg), source, size, reference, runs),
        Kind::VimageImageIoHeic => run(ImageIo(Format::Heic), source, size, reference, runs),
        Kind::VtJpeg => run(GpuCodec::new(Gpu::vt()?, Codec::Jpeg), source, size, reference, runs),
        Kind::VtHevc => run(GpuCodec::new(Gpu::vt()?, Codec::Hevc), source, size, reference, runs),
        Kind::VtRaw => run(Raw(Gpu::vt()?), source, size, reference, runs),
        Kind::MpsBilinearRaw => run(Raw(Gpu::metal(Filter::Bilinear)?), source, size, reference, runs),
        Kind::MpsLanczosRaw => run(Raw(lanczos()?), source, size, reference, runs),
        Kind::MpsLanczosVtJpeg => run(GpuCodec::new(lanczos()?, Codec::Jpeg), source, size, reference, runs),
        Kind::MpsLanczosVtHevc => run(GpuCodec::new(lanczos()?, Codec::Hevc), source, size, reference, runs),
    }?;
    row.pipeline = kind.name();
    Ok(row)
}

fn run<P: Pipeline>(
    mut pipeline: P,
    source: &Source,
    size: Size,
    reference: &Frame,
    runs: usize,
) -> Result<Row> {
    let mut notes = pipeline.prepare(size)?;
    let mut stages: [Vec<Took>; 4] = Default::default();
    let mut last = None;
    for run in 0..super::WARMUP + runs {
        let (scaled, scale) = clock::time(|| pipeline.scale(source, size))?;
        let (kept, encode) = clock::time(|| pipeline.encode(scaled))?;
        let (shown, decode) = clock::time(|| pipeline.decode(&kept))?;
        if run >= super::WARMUP {
            for (stage, took) in stages.iter_mut().zip([scale, encode, decode]) {
                stage.push(took);
            }
            stages[3].push(scale + encode + decode);
        }
        last = Some((kept, shown));
    }
    let (kept, shown) = last.context("no runs")?;
    let quality = quality::compare(&P::pixels(&shown)?, reference)?;
    notes.extend(pipeline.notes(&kept, runs)?);
    let [scale, encode, decode, total] = stages.map(|took| clock::median(&took));
    Ok(Row {
        pipeline: "",
        page: String::new(),
        width: size.width,
        height: size.height,
        runs,
        scale,
        encode,
        decode,
        total,
        bytes: P::bytes(&kept),
        quality,
        notes,
    })
}
