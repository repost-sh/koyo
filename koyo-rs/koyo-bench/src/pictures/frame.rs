//! A picture's pixels in memory: four bytes a pixel, blue first, opaque, rows packed, as
//! Quartz draws them and GPUI's sprites take them.

use std::path::Path;

use anyhow::{Context as _, Result};
use image::{ImageFormat, RgbaImage};

/// How big a picture is, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    /// This size made `width` across, its shape kept as near as an even height keeps it: the
    /// codecs that subsample colour 4:2:0 keep whole pairs of rows, and `VideoToolbox`'s HEVC
    /// drops an odd last row.
    pub fn at_width(self, width: u32) -> Size {
        let pairs = (u64::from(self.height) * u64::from(width) + u64::from(self.width))
            / (2 * u64::from(self.width.max(1)));
        Size {
            width,
            height: u32::try_from(pairs * 2).unwrap_or(u32::MAX).max(2),
        }
    }

    pub fn pixels(self) -> usize {
        self.width as usize * self.height as usize
    }
}

#[derive(Clone)]
pub struct Frame {
    pub size: Size,
    pub pixels: Vec<u8>,
}

impl Frame {
    pub fn row_bytes(&self) -> usize {
        self.size.width as usize * 4
    }

    /// The pixels in `image`'s order, red first.
    pub fn to_rgba(&self) -> Result<RgbaImage> {
        let mut pixels = self.pixels.clone();
        swap_red_blue(&mut pixels);
        RgbaImage::from_raw(self.size.width, self.size.height, pixels)
            .context("a frame's pixels don't fill its size")
    }

    /// `image`'s pixels, red first, in a frame's order.
    pub fn from_rgba(image: RgbaImage) -> Frame {
        let size = Size {
            width: image.width(),
            height: image.height(),
        };
        let mut pixels = image.into_raw();
        swap_red_blue(&mut pixels);
        Frame { size, pixels }
    }

    pub fn read_png(path: &Path) -> Result<Frame> {
        let image = image::open(path).with_context(|| format!("reading {}", path.display()))?;
        Ok(Frame::from_rgba(image.into_rgba8()))
    }

    pub fn png(&self) -> Result<Vec<u8>> {
        let mut png = Vec::new();
        self.to_rgba()?
            .write_to(&mut std::io::Cursor::new(&mut png), ImageFormat::Png)
            .context("writing a frame as PNG")?;
        Ok(png)
    }
}

/// Turns four-byte pixels from blue first to red first, or back.
pub fn swap_red_blue(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_smaller_size_keeps_the_shape_to_the_nearest_even_height() {
        let pane = Size {
            width: 2400,
            height: 1600,
        };
        let heights: Vec<u32> = [640, 960, 1280, 1600, 2400]
            .into_iter()
            .map(|width| pane.at_width(width).height)
            .collect();
        assert_eq!(heights, [426, 640, 854, 1066, 1600]);
        let wide = Size {
            width: 3200,
            height: 2000,
        };
        assert_eq!(wide.at_width(640).height, 400);
    }
}
