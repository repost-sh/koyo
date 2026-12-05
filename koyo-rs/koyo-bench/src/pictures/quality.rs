//! How close a picture shown is to the frame it was taken of, at its own size: compared with a
//! careful downscale of the frame (Lanczos3, over every source pixel), so a coarse scaler and
//! a lossy codec both show. PSNR is over red, green and blue; SSIM over luma, in 8 by 8
//! windows 4 pixels apart, as x264 computes it.

use anyhow::{Result, bail};
use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use serde::Serialize;

use super::frame::{Frame, Size};

/// `frame` made `size`, as carefully as it can be: the picture every other is held to.
pub fn reference(frame: &Frame, size: Size) -> Result<Frame> {
    if size == frame.size {
        return Ok(frame.clone());
    }
    let source = ImageRef::new(
        frame.size.width,
        frame.size.height,
        &frame.pixels,
        PixelType::U8x4,
    )?;
    let mut scaled = Image::new(size.width, size.height, PixelType::U8x4);
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3))
        .use_alpha(false);
    Resizer::new().resize(&source, &mut scaled, &options)?;
    Ok(Frame {
        size,
        pixels: scaled.into_vec(),
    })
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Quality {
    /// `None` when the picture is the reference, pixel for pixel.
    pub psnr_db: Option<f64>,
    pub ssim: f64,
}

pub fn compare(shown: &Frame, reference: &Frame) -> Result<Quality> {
    if shown.size != reference.size {
        bail!(
            "a picture {:?} compared with a reference {:?}",
            shown.size,
            reference.size
        );
    }
    Ok(Quality {
        psnr_db: psnr(&shown.pixels, &reference.pixels),
        ssim: ssim(&luma(shown), &luma(reference), shown.size),
    })
}

fn psnr(a: &[u8], b: &[u8]) -> Option<f64> {
    let (mut squared, mut count) = (0u64, 0u64);
    for (a, b) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
        for channel in 0..3 {
            let difference = u64::from(a[channel].abs_diff(b[channel]));
            squared += difference * difference;
        }
        count += 3;
    }
    (squared > 0).then(|| {
        let mean = squared as f64 / count as f64;
        10. * (255. * 255. / mean).log10()
    })
}

/// Rec. 601 luma of each pixel, blue first in, as x264's SSIM reads a picture.
fn luma(frame: &Frame) -> Vec<f64> {
    frame
        .pixels
        .as_chunks::<4>().0.iter()
        .map(|p| 0.114 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.299 * f64::from(p[2]))
        .collect()
}

const WINDOW: usize = 8;
const STEP: usize = 4;

fn ssim(a: &[f64], b: &[f64], size: Size) -> f64 {
    let (width, height) = (size.width as usize, size.height as usize);
    if width < WINDOW || height < WINDOW {
        return 1.;
    }
    let c1 = (0.01_f64 * 255.).powi(2);
    let c2 = (0.03_f64 * 255.).powi(2);
    let n = (WINDOW * WINDOW) as f64;
    let (mut total, mut windows) = (0., 0usize);
    for top in (0..=height - WINDOW).step_by(STEP) {
        for left in (0..=width - WINDOW).step_by(STEP) {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0., 0., 0., 0., 0.);
            for row in top..top + WINDOW {
                let at = row * width + left;
                for (x, y) in a[at..at + WINDOW].iter().zip(&b[at..at + WINDOW]) {
                    sa += x;
                    sb += y;
                    saa += x * x;
                    sbb += y * y;
                    sab += x * y;
                }
            }
            let (ma, mb) = (sa / n, sb / n);
            let va = saa / n - ma * ma;
            let vb = sbb / n - mb * mb;
            let cov = sab / n - ma * mb;
            total += ((2. * ma * mb + c1) * (2. * cov + c2))
                / ((ma * ma + mb * mb + c1) * (va + vb + c2));
            windows += 1;
        }
    }
    total / windows as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(size: Size, pixel: impl Fn(usize) -> [u8; 4]) -> Frame {
        Frame {
            size,
            pixels: (0..size.pixels()).flat_map(pixel).collect(),
        }
    }

    #[test]
    fn a_picture_is_its_own_perfect_match_and_noise_lowers_both_measures() {
        let size = Size {
            width: 64,
            height: 48,
        };
        let pattern = |i: usize| {
            let v = ((i * 37) % 251) as u8;
            [v, v / 2, 255 - v, 255]
        };
        let clean = frame(size, pattern);
        let same = compare(&clean, &clean).unwrap();
        assert_eq!(same.psnr_db, None);
        assert!((same.ssim - 1.).abs() < 1e-9);
        let noisy = frame(size, |i| {
            let [b, g, r, a] = pattern(i);
            let noise = if i % 3 == 0 { 9 } else { 0 };
            [b.saturating_add(noise), g, r.saturating_sub(noise), a]
        });
        let worse = compare(&noisy, &clean).unwrap();
        let psnr = worse.psnr_db.unwrap();
        assert!(psnr > 20. && psnr < 60., "{psnr}");
        assert!(worse.ssim < 1. && worse.ssim > 0.5, "{}", worse.ssim);
    }
}
