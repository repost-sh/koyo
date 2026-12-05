//! Frames as Quartz reads and writes them: a bitmap context drawing into a frame's pixels, and
//! an image made of a frame's pixels without copying them.

use std::ffi::c_void;
use std::ptr::NonNull;

use anyhow::{Context as _, Result};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGContext,
    CGDataProvider, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo, kCGColorSpaceSRGB,
};

use super::frame::{Frame, Size};

pub fn srgb() -> Result<CFRetained<CGColorSpace>> {
    // SAFETY: a constant Quartz defines.
    CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })).context("there's no sRGB")
}

/// Blue first in memory, the alpha byte last and multiplied in (always opaque here).
fn context_info() -> u32 {
    CGImageByteOrderInfo::Order32Little.0 | CGImageAlphaInfo::PremultipliedFirst.0
}

/// Draws into `pixels`, a frame of `size`, with `draw`: the context lives only as long as the
/// call, so it never outlives the pixels it writes.
pub fn drawing<T>(pixels: &mut [u8], size: Size, draw: impl FnOnce(&CGContext) -> T) -> Result<T> {
    anyhow::ensure!(pixels.len() == size.pixels() * 4, "pixels that don't fill their size");
    let srgb = srgb()?;
    // SAFETY: `pixels` is `width * 4` bytes a row for `height` rows, borrowed for longer than
    // the context, which this function drops before it returns.
    let context = unsafe {
        CGBitmapContextCreate(
            pixels.as_mut_ptr().cast::<c_void>(),
            size.width as usize,
            size.height as usize,
            8,
            size.width as usize * 4,
            Some(&srgb),
            context_info(),
        )
    }
    .context("Quartz won't make a bitmap context")?;
    Ok(draw(&context))
}

unsafe extern "C-unwind" fn release_pixels(info: *mut c_void, _: NonNull<c_void>, _: usize) {
    // SAFETY: `info` is the box `image` gave the provider, which calls this once, when it's
    // done with the pixels.
    drop(unsafe { Box::from_raw(info.cast::<Vec<u8>>()) });
}

/// `frame` as an image Quartz and `ImageIO` read, owning its pixels without a copy: the provider
/// frees them when the last image of them goes.
pub fn image(frame: Frame) -> Result<CFRetained<CGImage>> {
    let size = frame.size;
    let row_bytes = frame.row_bytes();
    let pixels = Box::new(frame.pixels);
    let (data, length) = (pixels.as_ptr(), pixels.len());
    let info = Box::into_raw(pixels);
    // SAFETY: `data` is `length` bytes the box at `info` owns, which `release_pixels` frees
    // once the provider is done with them; nothing else touches the box meanwhile.
    let provider =
        unsafe { CGDataProvider::with_data(info.cast(), data.cast(), length, Some(release_pixels)) };
    let Some(provider) = provider else {
        // SAFETY: the provider wasn't made, so the box is still only `info`'s.
        drop(unsafe { Box::from_raw(info) });
        anyhow::bail!("Quartz won't make a data provider");
    };
    let info = CGBitmapInfo(
        CGImageByteOrderInfo::Order32Little.0 | CGImageAlphaInfo::NoneSkipFirst.0,
    );
    let srgb = srgb()?;
    // SAFETY: the provider holds `height` rows of `row_bytes`, four bytes a pixel, blue first
    // with the last byte unused, in sRGB; no decode array.
    unsafe {
        CGImage::new(
            size.width as usize,
            size.height as usize,
            8,
            32,
            row_bytes,
            Some(&srgb),
            info,
            Some(&provider),
            std::ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
    .context("Quartz won't make an image of a frame")
}

/// What `image` shows, drawn into a frame of its own size: how a decoded picture is made
/// paintable, and what forces `ImageIO`'s lazy decode to happen.
pub fn draw(image: &CGImage) -> Result<Frame> {
    let size = Size {
        width: u32::try_from(CGImage::width(Some(image)))?,
        height: u32::try_from(CGImage::height(Some(image)))?,
    };
    let mut pixels = vec![0u8; size.pixels() * 4];
    drawing(&mut pixels, size, |context| {
        CGContext::draw_image(Some(context), bounds(size), Some(image));
    })?;
    Ok(Frame { size, pixels })
}

/// The whole of a frame of `size`, in Quartz's coordinates, which are its pixels.
pub fn bounds(size: Size) -> CGRect {
    CGRect::new(
        CGPoint::new(0., 0.),
        CGSize::new(f64::from(size.width), f64::from(size.height)),
    )
}
