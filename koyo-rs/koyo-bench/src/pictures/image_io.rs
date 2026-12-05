//! `ImageIO`, the system's own codecs: JPEG, and HEIC (one HEVC frame in a HEIF file), which
//! Apple Silicon can encode and decode on its media engine. Encoding takes a `CGImage` of the
//! frame's pixels, uncopied; decoding draws the picture into a frame of its size, which is
//! what makes `ImageIO` decode it at all.

use anyhow::{Context as _, Result, bail};
use objc2_core_foundation::{CFData, CFDictionary, CFMutableData, CFNumber, CFString, CFType};
use objc2_image_io::{CGImageDestination, CGImageSource, kCGImageDestinationLossyCompressionQuality};

use super::frame::Frame;
use super::quartz;

#[derive(Clone, Copy, Debug)]
pub enum Format {
    Jpeg,
    Heic,
}

impl Format {
    fn uti(self) -> &'static str {
        match self {
            Format::Jpeg => "public.jpeg",
            Format::Heic => "public.heic",
        }
    }
}

/// `frame` compressed to `format` at `quality`, from 0 to 1.
pub fn encode(frame: Frame, format: Format, quality: f64) -> Result<Vec<u8>> {
    let image = quartz::image(frame)?;
    let file = CFMutableData::new(None, 0).context("there's no memory to compress it")?;
    let kind = CFString::from_static_str(format.uti());
    // SAFETY: a type ImageIO names, for one image, with no options.
    let destination = unsafe { CGImageDestination::with_data(&file, &kind, 1, None) }
        .with_context(|| format!("ImageIO has no {} encoder", format.uti()))?;
    // SAFETY: a constant ImageIO defines.
    let key = unsafe { kCGImageDestinationLossyCompressionQuality };
    let quality = CFNumber::new_f64(quality);
    let keys: [&CFString; 1] = [key];
    let values: [&CFType; 1] = [&quality];
    let properties = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
    // SAFETY: the image, and the one property ImageIO documents for a lossy destination.
    let written = unsafe {
        destination.add_image(&image, Some(properties.as_opaque()));
        destination.finalize()
    };
    if !written {
        bail!("ImageIO couldn't compress a picture to {}", format.uti());
    }
    // SAFETY: the data is the destination's, which nothing writes to once it's finalized.
    Ok(unsafe { file.as_bytes_unchecked() }.to_vec())
}

/// A picture `ImageIO` reads, of any format it knows, decoded into a frame.
pub fn decode(file: &[u8]) -> Result<Frame> {
    let data = CFData::from_bytes(file);
    // SAFETY: the data, with no options.
    let source = unsafe { CGImageSource::with_data(&data, None) }
        .context("ImageIO can't read the picture")?;
    // SAFETY: the first image, with no options.
    let image = unsafe { source.image_at_index(0, None) }
        .context("ImageIO can't decode the picture")?;
    quartz::draw(&image)
}
