//! `VideoToolbox` on pixel buffers backed by `IOSurfaces`, the kind the renderer copies a tab's
//! frame into and GPUI paints with `paint_surface`: the GPU's scaler (`VTPixelTransferSession`),
//! and single frames compressed to JPEG or HEVC and decompressed again (`codec`).

mod codec;

use std::ptr::NonNull;

use anyhow::{Context as _, Result, bail};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetHeight, CVPixelBufferGetIOSurface, CVPixelBufferGetWidth,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVPixelBufferIOSurfacePropertiesKey,
    kCVPixelBufferMetalCompatibilityKey, kCVPixelBufferPixelFormatTypeKey,
    kCVPixelFormatType_32BGRA, kCVReturnSuccess,
};
use objc2_video_toolbox::{
    VTPixelTransferSession, VTSession, VTSessionCopyProperty, VTSessionSetProperty,
    kVTDownsamplingMode_Average, kVTPixelTransferPropertyKey_DownsamplingMode,
};

pub use self::codec::{Codec, Decoder, Encoder};

use super::frame::{Frame, Size};

/// What every buffer here is made with, and what a decoder is asked to write: blue first,
/// backed by an `IOSurface`, and one Metal can read as a texture.
fn attributes() -> CFRetained<CFDictionary<CFString, CFType>> {
    let no_properties = CFDictionary::<CFString, CFType>::from_slices(&[], &[]);
    let format = CFNumber::new_i32(i32::from_be_bytes(kCVPixelFormatType_32BGRA.to_be_bytes()));
    // SAFETY: constants CoreVideo defines.
    let keys: [&CFString; 3] = unsafe {
        [
            kCVPixelBufferPixelFormatTypeKey,
            kCVPixelBufferIOSurfacePropertiesKey,
            kCVPixelBufferMetalCompatibilityKey,
        ]
    };
    let values: [&CFType; 3] = [&format, &no_properties, CFBoolean::new(true)];
    CFDictionary::<CFString, CFType>::from_slices(&keys, &values)
}

/// A blue-first buffer of `size` on an `IOSurface` of its own.
pub fn surface(size: Size) -> Result<CFRetained<CVPixelBuffer>> {
    let attributes = attributes();
    let mut buffer = std::ptr::null_mut();
    // SAFETY: `buffer` is a valid out-pointer; the attributes are CoreVideo's own keys.
    let status = unsafe {
        CVPixelBufferCreate(
            None,
            size.width as usize,
            size.height as usize,
            kCVPixelFormatType_32BGRA,
            Some(attributes.as_opaque()),
            NonNull::from(&mut buffer),
        )
    };
    if status != kCVReturnSuccess {
        bail!("CoreVideo won't make a {size:?} buffer: {status}");
    }
    // SAFETY: a buffer created for the caller, who owns it.
    NonNull::new(buffer)
        .map(|buffer| unsafe { CFRetained::from_raw(buffer) })
        .context("CoreVideo made no buffer")
}

/// What a buffer's `IOSurface` takes in memory, alignment and all.
pub fn bytes(buffer: &CVPixelBuffer) -> usize {
    CVPixelBufferGetIOSurface(Some(buffer)).map_or(0, |surface| surface.alloc_size())
}

/// Runs `work` on a buffer's rows, its base address locked for as long, read only or not.
fn locked<T>(
    buffer: &CVPixelBuffer,
    flags: CVPixelBufferLockFlags,
    work: impl FnOnce(*mut u8, usize) -> T,
) -> Result<T> {
    // SAFETY: a buffer that lives for the call, locked and unlocked with the same flags.
    let status = unsafe { CVPixelBufferLockBaseAddress(buffer, flags) };
    if status != kCVReturnSuccess {
        bail!("a buffer won't lock: {status}");
    }
    let base = CVPixelBufferGetBaseAddress(buffer).cast::<u8>();
    let done = (!base.is_null()).then(|| work(base, CVPixelBufferGetBytesPerRow(buffer)));
    // SAFETY: locked above with these flags.
    unsafe { CVPixelBufferUnlockBaseAddress(buffer, flags) };
    done.context("a locked buffer has no memory")
}

/// `frame` in a buffer of its own, row by row, as the renderer's copy of a tab's frame is.
pub fn upload(frame: &Frame) -> Result<CFRetained<CVPixelBuffer>> {
    let buffer = surface(frame.size)?;
    let row = frame.row_bytes();
    locked(&buffer, CVPixelBufferLockFlags(0), |base, stride| {
        for (y, line) in frame.pixels.chunks_exact(row).enumerate() {
            // SAFETY: the buffer holds `height` rows of `stride` bytes, each at least `row`
            // wide, and is locked for writing; `line` is `row` bytes of the frame.
            unsafe { std::ptr::copy_nonoverlapping(line.as_ptr(), base.add(y * stride), row) };
        }
    })?;
    Ok(buffer)
}

/// A blue-first buffer's pixels, read back into a frame.
pub fn read(buffer: &CVPixelBuffer) -> Result<Frame> {
    let size = Size {
        width: u32::try_from(CVPixelBufferGetWidth(buffer))?,
        height: u32::try_from(CVPixelBufferGetHeight(buffer))?,
    };
    let row = size.width as usize * 4;
    let mut pixels = vec![0u8; size.pixels() * 4];
    locked(buffer, CVPixelBufferLockFlags::ReadOnly, |base, stride| {
        for (y, line) in pixels.chunks_exact_mut(row).enumerate() {
            // SAFETY: as in `upload`, read only.
            unsafe { std::ptr::copy_nonoverlapping(base.add(y * stride), line.as_mut_ptr(), row) };
        }
    })?;
    Ok(Frame { size, pixels })
}

fn set(session: &VTSession, key: &CFString, value: &CFType) -> Result<()> {
    // SAFETY: a key the session documents, with a value of the type it takes.
    let status = unsafe { VTSessionSetProperty(session, key, Some(value)) };
    if status != 0 {
        bail!("VideoToolbox won't set {key}: {status}");
    }
    Ok(())
}

/// A boolean property of a session, when it has one.
fn flag(session: &VTSession, key: &CFString) -> Option<bool> {
    let mut value: *const CFType = std::ptr::null();
    // SAFETY: `value` is a valid out-pointer, which receives a retained value or none.
    let status = unsafe {
        VTSessionCopyProperty(session, key, None, (&raw mut value).cast())
    };
    let value = NonNull::new(value.cast_mut()).filter(|_| status == 0)?;
    // SAFETY: a value copied for the caller, who owns it.
    let value = unsafe { CFRetained::from_raw(value) };
    value.downcast_ref::<CFBoolean>().map(CFBoolean::as_bool)
}

/// The GPU's scaler, a session kept from one picture to the next. It averages what it makes
/// smaller, rather than picking pixels.
pub struct Scaler {
    session: CFRetained<VTPixelTransferSession>,
}

impl Scaler {
    pub fn new() -> Result<Scaler> {
        let mut session = std::ptr::null_mut();
        // SAFETY: `session` is a valid out-pointer.
        let status = unsafe { VTPixelTransferSession::create(None, NonNull::from(&mut session)) };
        if status != 0 {
            bail!("VideoToolbox won't make a transfer session: {status}");
        }
        // SAFETY: a session created for the caller, who owns it.
        let session = NonNull::new(session)
            .map(|session| unsafe { CFRetained::from_raw(session) })
            .context("VideoToolbox made no transfer session")?;
        // SAFETY: constants VideoToolbox defines.
        let (key, average) = unsafe {
            (
                kVTPixelTransferPropertyKey_DownsamplingMode,
                kVTDownsamplingMode_Average,
            )
        };
        set(&session, key, average)?;
        Ok(Scaler { session })
    }

    /// `source` copied into a new buffer of `size`, scaled on the way.
    pub fn scale(&self, source: &CVPixelBuffer, size: Size) -> Result<CFRetained<CVPixelBuffer>> {
        let scaled = surface(size)?;
        // SAFETY: two live buffers, which the call reads and writes before it returns.
        let status = unsafe { self.session.transfer_image(source, &scaled) };
        if status != 0 {
            bail!("VideoToolbox couldn't scale a picture: {status}");
        }
        Ok(scaled)
    }
}

impl Drop for Scaler {
    fn drop(&mut self) {
        // SAFETY: the session is this scaler's, and isn't used after this.
        unsafe { self.session.invalidate() };
    }
}
