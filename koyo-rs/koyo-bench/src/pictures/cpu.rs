//! The ways that run on the CPU: `image` as the browser's stand-in uses it today, SIMD scaling
//! (`fast_image_resize`, NEON here; Accelerate's vImage, which spreads over the cores), and
//! JPEG codecs other than `image`'s: `jpeg-encoder` (its SIMD is x86's only, so it runs plain
//! here), `zune-jpeg` (NEON), and libjpeg-turbo (NEON), the codec Chrome itself uses.

use std::ffi::c_void;
use std::io::Cursor;

use anyhow::{Context as _, Result, bail};
use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::codecs::jpeg::JpegEncoder;
use image::{ImageFormat, RgbImage};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use super::frame::{Frame, Size};

/// The quality every JPEG is kept at, as the stand-in keeps its own.
pub const JPEG_QUALITY: u8 = 80;

/// `frame` as `image` takes it, red, green and blue, then made `size` with a triangle filter,
/// as the stand-in makes its picture smaller: the conversion stands for its decode's.
pub fn image_scale(frame: &Frame, size: Size) -> Result<RgbImage> {
    let rgb: Vec<u8> = (frame.pixels.as_chunks::<4>().0.iter())
        .flat_map(|p| [p[2], p[1], p[0]])
        .collect();
    let rgb = RgbImage::from_raw(frame.size.width, frame.size.height, rgb)
        .context("a frame's pixels don't fill its size")?;
    if size == frame.size {
        return Ok(rgb);
    }
    Ok(image::imageops::resize(
        &rgb,
        size.width,
        size.height,
        image::imageops::FilterType::Triangle,
    ))
}

/// `image`'s JPEG encoder, which subsamples colour 4:2:2 and can't be told otherwise.
pub fn image_encode(rgb: &RgbImage) -> Result<Vec<u8>> {
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut Cursor::new(&mut jpeg), JPEG_QUALITY).encode_image(rgb)?;
    Ok(jpeg)
}

/// A JPEG read as the stand-in reads it to show it: `image` (which decodes with `zune-jpeg`),
/// then every pixel turned blue first.
pub fn image_decode(jpeg: &[u8]) -> Result<Frame> {
    let image = image::load_from_memory_with_format(jpeg, ImageFormat::Jpeg)?;
    Ok(Frame::from_rgba(image.into_rgba8()))
}

/// `frame` made `size` by `fast_image_resize`'s bilinear convolution, which reads every source
/// pixel as `image`'s triangle filter does.
pub fn fir_scale(resizer: &mut Resizer, frame: &Frame, size: Size) -> Result<Frame> {
    let source = ImageRef::new(
        frame.size.width,
        frame.size.height,
        &frame.pixels,
        PixelType::U8x4,
    )?;
    let mut scaled = Image::new(size.width, size.height, PixelType::U8x4);
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
        .use_alpha(false);
    resizer.resize(&source, &mut scaled, &options)?;
    Ok(Frame {
        size,
        pixels: scaled.into_vec(),
    })
}

/// `jpeg-encoder`, colour subsampled 4:2:0 as the other JPEG encoders here do.
pub fn jpeg_encoder_encode(frame: &Frame) -> Result<Vec<u8>> {
    let mut jpeg = Vec::new();
    let mut encoder = jpeg_encoder::Encoder::new(&mut jpeg, JPEG_QUALITY);
    encoder.set_sampling_factor(jpeg_encoder::SamplingFactor::R_4_2_0);
    encoder.encode(
        &frame.pixels,
        u16::try_from(frame.size.width)?,
        u16::try_from(frame.size.height)?,
        jpeg_encoder::ColorType::Bgra,
    )?;
    Ok(jpeg)
}

/// `zune-jpeg`, straight to blue-first pixels.
pub fn zune_decode(jpeg: &[u8]) -> Result<Frame> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::BGRA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
    let pixels = decoder.decode()?;
    let info = decoder.info().context("a decoded JPEG has no size")?;
    Ok(Frame {
        size: Size {
            width: u32::from(info.width),
            height: u32::from(info.height),
        },
        pixels,
    })
}

/// libjpeg-turbo's compressor and decompressor, kept from one picture to the next as a
/// thread that takes pictures would keep them.
pub struct Turbo {
    compressor: turbojpeg::Compressor,
    decompressor: turbojpeg::Decompressor,
}

impl Turbo {
    pub fn new(quality: u8) -> Result<Turbo> {
        let mut compressor = turbojpeg::Compressor::new()?;
        compressor.set_quality(i32::from(quality))?;
        compressor.set_subsamp(turbojpeg::Subsamp::Sub2x2)?;
        Ok(Turbo {
            compressor,
            decompressor: turbojpeg::Decompressor::new()?,
        })
    }

    pub fn encode(&mut self, frame: &Frame) -> Result<Vec<u8>> {
        let image = turbojpeg::Image {
            pixels: frame.pixels.as_slice(),
            width: frame.size.width as usize,
            pitch: frame.row_bytes(),
            height: frame.size.height as usize,
            format: turbojpeg::PixelFormat::BGRA,
        };
        Ok(self.compressor.compress_to_vec(image)?)
    }

    pub fn decode(&mut self, jpeg: &[u8]) -> Result<Frame> {
        let header = self.decompressor.read_header(jpeg)?;
        let size = Size {
            width: u32::try_from(header.width)?,
            height: u32::try_from(header.height)?,
        };
        let mut pixels = vec![0; size.pixels() * 4];
        let image = turbojpeg::Image {
            pixels: pixels.as_mut_slice(),
            width: header.width,
            pitch: header.width * 4,
            height: header.height,
            format: turbojpeg::PixelFormat::BGRA,
        };
        self.decompressor.decompress(jpeg, image)?;
        Ok(Frame { size, pixels })
    }
}

/// Accelerate's `vImage_Buffer`: an image's pixels, as vImage reads and writes them.
#[repr(C)]
struct VImageBuffer {
    data: *mut c_void,
    height: usize,
    width: usize,
    row_bytes: usize,
}

#[link(name = "Accelerate", kind = "framework")]
unsafe extern "C" {
    fn vImageScale_ARGB8888(
        source: *const VImageBuffer,
        destination: *const VImageBuffer,
        temporary: *mut c_void,
        flags: u32,
    ) -> isize;
}

/// vImage's default resampling, a Lanczos kernel, spread over the cores. It reads any four
/// channels of eight bits alike, blue first as well as alpha first.
pub fn vimage_scale(frame: &Frame, size: Size) -> Result<Frame> {
    let mut pixels = vec![0u8; size.pixels() * 4];
    let source = VImageBuffer {
        data: frame.pixels.as_ptr().cast_mut().cast(),
        height: frame.size.height as usize,
        width: frame.size.width as usize,
        row_bytes: frame.row_bytes(),
    };
    let destination = VImageBuffer {
        data: pixels.as_mut_ptr().cast(),
        height: size.height as usize,
        width: size.width as usize,
        row_bytes: size.width as usize * 4,
    };
    // SAFETY: both buffers describe memory that's theirs for the whole call, the source read
    // only, at their own sizes and rows; no temporary buffer and no flags, so vImage
    // allocates what it needs itself.
    let error = unsafe { vImageScale_ARGB8888(&raw const source, &raw const destination, std::ptr::null_mut(), 0) };
    if error != 0 {
        bail!("vImageScale_ARGB8888 failed: {error}");
    }
    Ok(Frame { size, pixels })
}
