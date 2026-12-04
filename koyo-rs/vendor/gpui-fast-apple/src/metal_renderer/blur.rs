//! Koyo: what floats over a window's content blurring what's under it (`set_surface_blur`).
//!
//! A surface marked so draws, over its bounds as far as its content mask shows them, what the
//! frame holds under it by the time it's drawn, blurred: the colour pass is ended, the part of
//! the frame under it and a blur's reach round it is copied out, with smaller copies of it, and
//! the pass is started again, loading what it drew, to draw the copy back blurred. What's drawn
//! over the surface after, a card's tint and what's on it, is drawn over the blur.
//!
//! Only what the frame being drawn holds is blurred: in a window drawn in layers
//! (`fast/composition.rs`), a surface on a layer over the lowest blurs that layer's own
//! drawing alone, not the layers or native views under it.

use anyhow::{Context as _, Result};
use gpui::{Bounds, Corners, PaintSurface, ScaledPixels, point, size};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_core_video::CVPixelBuffer;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLCommandBuffer, MTLCommandEncoder, MTLDevice, MTLOrigin,
    MTLPixelFormat, MTLRenderCommandEncoder, MTLSize, MTLStorageMode,
    MTLTexture, MTLTextureDescriptor, MTLTextureUsage,
};
use std::{mem, ptr};

use super::{ColourPass, Mark, MetalRenderer, SurfaceInputIndex, mark_surface};

/// How far past a blurred surface's bounds the frame is copied, in the blur's radii: as far as
/// the blur's samples reach, the copies they're taken from averaging half a radius round them.
const REACH: f32 = 3.;

/// Koyo: how a surface blurs what's under it (`set_surface_blur`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blur {
    /// How far a pixel's colour spreads, in the frame's pixels: the standard deviation of the
    /// Gaussian it's spread by, as CSS's `blur()` gives it.
    pub radius: f32,
    /// How round the surface's corners are, in the frame's pixels. One past half the surface's
    /// shorter side is taken as that half.
    pub corner: f32,
}

/// Koyo: marks `buffer`, a BGRA one of any size, as blurring what's under it. Painted in a
/// scene, its bounds, as far as its content mask and the rounded clips over it show them, and
/// rounded as `blur.corner` says, show what the frame holds under them by then, blurred as
/// `blur.radius` says. It draws nothing where the frame can't be read: the first frame of a
/// layer that isn't yet read from. The buffer keeps the mark for every scene that draws it
/// after.
pub fn set_surface_blur(buffer: &CVPixelBuffer, blur: Blur) {
    mark_surface(buffer, Mark::Blur(blur));
}

/// What `blur_vertex` and `blur_fragment` take of a blurred surface.
#[repr(C)]
struct BlurSurface {
    quad: Bounds<ScaledPixels>,
    /// The surface's bounds, which its corners round.
    shape: Bounds<ScaledPixels>,
    /// The part of the frame copied out, in the frame's pixels.
    source: Bounds<ScaledPixels>,
    corners: Corners<ScaledPixels>,
    radius: f32,
    /// Which of the copies the samples are taken from: the one whose pixels are a radius wide.
    level: f32,
}

/// Koyo: the textures a renderer copies parts of its frames into to blur them, kept while the
/// frames after go on blurring parts of the same size.
#[derive(Default)]
pub(super) struct BlurCopies {
    kept: Vec<(Retained<ProtocolObject<dyn MTLTexture>>, bool)>,
}

impl BlurCopies {
    /// Lets go of the textures the last frame didn't blur into, as a frame begins.
    pub(super) fn begin_frame(&mut self) {
        self.kept.retain(|(_, used)| *used);
        for (_, used) in &mut self.kept {
            *used = false;
        }
    }

    /// A texture `extent` in size with `levels` copies, the first the full size: one kept, or a
    /// new one. Two blurs a frame draws can share one: the GPU runs what reads it for the first
    /// before what writes it for the second.
    fn take(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        extent: MTLSize,
        levels: usize,
    ) -> Option<Retained<ProtocolObject<dyn MTLTexture>>> {
        let fits = |texture: &ProtocolObject<dyn MTLTexture>| {
            (texture.width(), texture.height(), texture.mipmapLevelCount())
                == (extent.width, extent.height, levels)
        };
        if let Some((texture, used)) = self.kept.iter_mut().find(|(texture, _)| fits(texture)) {
            *used = true;
            return Some(texture.clone());
        }
        let descriptor = MTLTextureDescriptor::new();
        // SAFETY: the dimensions are positive, and `levels` is at most as many as halving the
        // longer side takes, which a 2D texture can have.
        unsafe {
            descriptor.setWidth(extent.width);
            descriptor.setHeight(extent.height);
            descriptor.setMipmapLevelCount(levels);
        }
        descriptor.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        descriptor.setUsage(MTLTextureUsage::ShaderRead | MTLTextureUsage::RenderTarget);
        descriptor.setStorageMode(MTLStorageMode::Private);
        let texture = device.newTextureWithDescriptor(&descriptor)?;
        self.kept.push((texture.clone(), true));
        Some(texture)
    }
}

impl MetalRenderer {
    /// Koyo: draws `surface`, marked with `blur`, in `pass`, whose encoder it ends and starts
    /// again: the encoder then has the pass's clips and nothing else bound. An error leaves no
    /// encoder open.
    pub(super) fn draw_blur(
        &mut self,
        surface: &PaintSurface,
        blur: Blur,
        pass: &ColourPass<'_>,
        encoder: &mut Retained<ProtocolObject<dyn MTLRenderCommandEncoder>>,
    ) -> Result<()> {
        let quad = surface.bounds.intersect(&surface.content_mask.bounds);
        if quad.size.width.0 <= 0. || quad.size.height.0 <= 0. || blur.radius <= 0. {
            return Ok(());
        }
        if !self.reads(pass.target) {
            return Ok(());
        }
        let reach = blur.radius * REACH;
        let left = (quad.origin.x.0 - reach).max(0.).floor();
        let top = (quad.origin.y.0 - reach).max(0.).floor();
        let right = (quad.right().0 + reach).min(pass.target.width() as f32).ceil();
        let bottom = (quad.bottom().0 + reach).min(pass.target.height() as f32).ceil();
        if right - left < 1. || bottom - top < 1. {
            return Ok(());
        }
        let extent = MTLSize {
            width: (right - left) as usize,
            height: (bottom - top) as usize,
            depth: 1,
        };
        let level = blur.radius.max(1.).log2();
        let most = usize::BITS - extent.width.max(extent.height).leading_zeros();
        let levels = (level.floor() as usize + 2).min(most as usize).max(1);
        let Some(copy) = self.blur_copies.take(&self.device, extent, levels) else {
            log::error!("a blur has no texture to copy the frame into");
            return Ok(());
        };

        encoder.endEncoding();
        let blit = pass
            .commands
            .blitCommandEncoder()
            .context("creating a blur's blit encoder")?;
        let origin = MTLOrigin {
            x: left as usize,
            y: top as usize,
            z: 0,
        };
        let start = MTLOrigin { x: 0, y: 0, z: 0 };
        // SAFETY: the part copied lies within the target, as clamped above, and `copy` is its
        // size, a texture of the same format.
        unsafe {
            blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                pass.target, 0, 0, origin, extent, &copy, 0, 0, start,
            );
        }
        if levels > 1 {
            blit.generateMipmapsForTexture(&copy);
        }
        blit.endEncoding();
        *encoder = super::new_command_encoder_for_texture(
            pass.commands,
            pass.target,
            pass.viewport,
            None,
        )?;
        (pass.rebind)(encoder);

        let shape = surface.bounds.size;
        let corner = blur.corner.min(shape.width.0.min(shape.height.0) / 2.);
        let params = BlurSurface {
            quad,
            shape: surface.bounds,
            source: Bounds {
                origin: point(ScaledPixels(left), ScaledPixels(top)),
                size: size(ScaledPixels(right - left), ScaledPixels(bottom - top)),
            },
            corners: Corners::all(ScaledPixels(corner)),
            radius: blur.radius,
            level: level.min((levels - 1) as f32),
        };
        // SAFETY: the unit vertices and the viewport match the blur shaders' slots, which
        // `draw_one` draws with next; Metal retains the buffer and copies the bytes.
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(
                Some(&self.unit_vertices),
                0,
                SurfaceInputIndex::Vertices as usize,
            );
            encoder.setVertexBytes_length_atIndex(
                ptr::NonNull::from(&pass.viewport).cast(),
                mem::size_of_val(&pass.viewport),
                SurfaceInputIndex::ViewportSize as usize,
            );
        }
        super::draw_one(&self.blur_pipeline_state, &params, &copy, encoder);
        Ok(())
    }
}

