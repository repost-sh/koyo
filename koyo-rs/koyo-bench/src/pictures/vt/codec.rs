//! One frame compressed to JPEG or HEVC by `VideoToolbox` and decompressed again into a buffer
//! GPUI can paint as it is. Each session says whether it runs on the media engine
//! (`kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder` and its decoder's twin).

use std::ptr::NonNull;
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context as _, Result, bail};
use block2::RcBlock;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, Type};
use objc2_core_media::{
    CMFormatDescription, CMSampleBuffer, CMTime, CMVideoCodecType, kCMTimeInvalid,
    kCMVideoCodecType_HEVC, kCMVideoCodecType_JPEG,
};
use objc2_core_video::{CVImageBuffer, CVPixelBuffer};
use objc2_video_toolbox::{
    VTCompressionSession, VTDecodeFrameFlags, VTDecodeInfoFlags, VTDecompressionSession,
    VTEncodeInfoFlags, kVTCompressionPropertyKey_AllowFrameReordering,
    kVTCompressionPropertyKey_MaxKeyFrameInterval, kVTCompressionPropertyKey_Quality,
    kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder,
    kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder,
    kVTEncodeFrameOptionKey_ForceKeyFrame,
    kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder,
    kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder,
};

use super::{attributes, flag, set};
use crate::pictures::frame::Size;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Jpeg,
    Hevc,
}

impl Codec {
    fn kind(self) -> CMVideoCodecType {
        match self {
            Codec::Jpeg => kCMVideoCodecType_JPEG,
            Codec::Hevc => kCMVideoCodecType_HEVC,
        }
    }
}

/// `{ key: true }`, as a specification asks for the media engine.
fn enabled(key: &CFString) -> CFRetained<CFDictionary<CFString, CFType>> {
    let keys: [&CFString; 1] = [key];
    let values: [&CFType; 1] = [CFBoolean::new(true)];
    CFDictionary::<CFString, CFType>::from_slices(&keys, &values)
}

/// What a session's output handler hands back, taken once the session has finished the frame.
type Slot<T> = Arc<Mutex<Option<Result<CFRetained<T>, i32>>>>;

fn take<T>(slot: &Slot<T>, what: &str) -> Result<CFRetained<T>> {
    let taken = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
    match taken {
        Some(Ok(done)) => Ok(done),
        Some(Err(status)) => bail!("VideoToolbox couldn't {what}: {status}"),
        None => bail!("VideoToolbox never finished a frame to {what}"),
    }
}

/// What the handler was handed: `done`, retained, when `status` says it's there.
fn keep<T: Type>(slot: &Slot<T>, status: i32, done: *mut T) {
    let result = match NonNull::new(done) {
        // SAFETY: a live object VideoToolbox lends the handler for the call; retained here
        // to outlive it.
        Some(done) if status == 0 => Ok(unsafe { CFRetained::retain(done) }),
        _ => Err(status),
    };
    *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
}

/// A compression session for pictures of one size, kept from one picture to the next as the
/// tab in sight would keep it: every frame is a key frame, nothing waits for a later one.
pub struct Encoder {
    session: CFRetained<VTCompressionSession>,
    frames: i64,
    /// Whether the media engine does the work.
    pub hardware: Option<bool>,
}

impl Encoder {
    pub fn new(codec: Codec, size: Size, quality: f64) -> Result<Encoder> {
        // SAFETY: a constant VideoToolbox defines.
        let specification =
            enabled(unsafe { kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder });
        let mut session = std::ptr::null_mut();
        // SAFETY: `session` is a valid out-pointer; no callback, as every frame is handed a
        // handler of its own.
        let status = unsafe {
            VTCompressionSession::create(
                None,
                i32::try_from(size.width)?,
                i32::try_from(size.height)?,
                codec.kind(),
                Some(specification.as_opaque()),
                None,
                None,
                None,
                std::ptr::null_mut(),
                NonNull::from(&mut session),
            )
        };
        if status != 0 {
            bail!("VideoToolbox won't make a {codec:?} encoder for {size:?}: {status}");
        }
        // SAFETY: a session created for the caller, who owns it.
        let session = NonNull::new(session)
            .map(|session| unsafe { CFRetained::from_raw(session) })
            .context("VideoToolbox made no encoder")?;
        // SAFETY: constants VideoToolbox defines.
        let quality_key = unsafe { kVTCompressionPropertyKey_Quality };
        set(&session, quality_key, &CFNumber::new_f64(quality))?;
        if codec == Codec::Hevc {
            // SAFETY: constants VideoToolbox defines.
            let (reordering, interval) = unsafe {
                (
                    kVTCompressionPropertyKey_AllowFrameReordering,
                    kVTCompressionPropertyKey_MaxKeyFrameInterval,
                )
            };
            set(&session, reordering, CFBoolean::new(false))?;
            set(&session, interval, &CFNumber::new_i32(1))?;
        }
        // SAFETY: a session just made, which nothing else uses yet.
        let status = unsafe { session.prepare_to_encode_frames() };
        if status != 0 {
            bail!("a {codec:?} encoder won't get ready: {status}");
        }
        // SAFETY: a constant VideoToolbox defines.
        let hardware = flag(&session, unsafe {
            kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder
        });
        Ok(Encoder {
            session,
            frames: 0,
            hardware,
        })
    }

    /// `buffer` compressed, a key frame, waited for.
    pub fn encode(&mut self, buffer: &CVPixelBuffer) -> Result<CFRetained<CMSampleBuffer>> {
        let slot: Slot<CMSampleBuffer> = Arc::default();
        let handed = Arc::clone(&slot);
        let handler: RcBlock<dyn Fn(i32, VTEncodeInfoFlags, *mut CMSampleBuffer)> =
            RcBlock::new(move |status, _, sample| keep(&handed, status, sample));
        // SAFETY: a constant VideoToolbox defines.
        let force = enabled(unsafe { kVTEncodeFrameOptionKey_ForceKeyFrame });
        // SAFETY: a timescale of 30 is valid; `invalid` is CoreMedia's constant.
        let (at, invalid) = unsafe { (CMTime::new(self.frames, 30), kCMTimeInvalid) };
        self.frames += 1;
        // SAFETY: a live buffer, frame properties the session documents, no info flags, and a
        // handler the session copies; `complete_frames` returns once it has run.
        let status = unsafe {
            let status = self.session.encode_frame_with_output_handler(
                buffer,
                at,
                invalid,
                Some(force.as_opaque()),
                std::ptr::null_mut(),
                RcBlock::as_ptr(&handler),
            );
            if status == 0 {
                self.session.complete_frames(invalid)
            } else {
                status
            }
        };
        if status != 0 {
            bail!("VideoToolbox couldn't compress a frame: {status}");
        }
        take(&slot, "compress a frame")
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: the session is this encoder's, and isn't used after this.
        unsafe { self.session.invalidate() };
    }
}

/// A decompression session, made for a picture's format and kept while pictures of that format
/// come, or made afresh for each.
#[derive(Default)]
pub struct Decoder {
    kept: Option<CFRetained<VTDecompressionSession>>,
    /// Whether the media engine did the last decode's work.
    pub hardware: Option<bool>,
}

impl Decoder {
    /// `sample` decompressed into a buffer of its own, blue first, on an `IOSurface`: by a
    /// session made for it and torn down after, as a tab coming back would decode its
    /// picture, or by the session kept from the last call when `warm`.
    pub fn decode(
        &mut self,
        sample: &CMSampleBuffer,
        warm: bool,
    ) -> Result<CFRetained<CVPixelBuffer>> {
        // SAFETY: a live sample buffer, which carries its format.
        let format = unsafe { sample.format_description() }.context("a frame with no format")?;
        let session = match self.kept.take() {
            Some(session) if warm => session,
            Some(old) => {
                // SAFETY: the old session is this decoder's, unused after this.
                unsafe { old.invalidate() };
                session(&format)?
            }
            None => session(&format)?,
        };
        let decoded = run(&session, sample);
        // SAFETY: a constant VideoToolbox defines.
        let key = unsafe { kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder };
        self.hardware = flag(&session, key);
        if warm {
            self.kept = Some(session);
        } else {
            // SAFETY: the session was made for this call, and isn't used after this.
            unsafe { session.invalidate() };
        }
        decoded
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        if let Some(session) = &self.kept {
            // SAFETY: the session is this decoder's, and isn't used after this.
            unsafe { session.invalidate() };
        }
    }
}

fn session(format: &CMFormatDescription) -> Result<CFRetained<VTDecompressionSession>> {
    // SAFETY: a constant VideoToolbox defines.
    let specification =
        enabled(unsafe { kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder });
    let mut session = std::ptr::null_mut();
    // SAFETY: `session` is a valid out-pointer; no callback record, as each frame is handed a
    // handler of its own; destination attributes of CoreVideo's own keys.
    let status = unsafe {
        VTDecompressionSession::create(
            None,
            format,
            Some(specification.as_opaque()),
            Some(attributes().as_opaque()),
            std::ptr::null(),
            NonNull::from(&mut session),
        )
    };
    if status != 0 {
        bail!("VideoToolbox won't make a decoder: {status}");
    }
    // SAFETY: a session created for the caller, who owns it.
    NonNull::new(session)
        .map(|session| unsafe { CFRetained::from_raw(session) })
        .context("VideoToolbox made no decoder")
}

fn run(session: &VTDecompressionSession, sample: &CMSampleBuffer) -> Result<CFRetained<CVPixelBuffer>> {
    let slot: Slot<CVImageBuffer> = Arc::default();
    let handed = Arc::clone(&slot);
    let handler: RcBlock<dyn Fn(i32, VTDecodeInfoFlags, *mut CVImageBuffer, CMTime, CMTime)> =
        RcBlock::new(move |status, _, image, _, _| keep(&handed, status, image));
    // SAFETY: a live sample, synchronous decoding (no flags), no info flags, and a handler the
    // session copies; `wait_for_asynchronous_frames` returns once it has run.
    let status = unsafe {
        let status = session.decode_frame_with_output_handler(
            sample,
            VTDecodeFrameFlags(0),
            std::ptr::null_mut(),
            RcBlock::as_ptr(&handler),
        );
        if status == 0 {
            session.wait_for_asynchronous_frames()
        } else {
            status
        }
    };
    if status != 0 {
        bail!("VideoToolbox couldn't decompress a frame: {status}");
    }
    take(&slot, "decompress a frame")
}
