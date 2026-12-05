//! Metal Performance Shaders' scalers, on textures of the same `IOSurfaces` `VideoToolbox` reads
//! and GPUI paints: Lanczos, which reads every source pixel under its kernel as the careful
//! CPU scalers do, and bilinear. Each picture is one command buffer, committed and waited for,
//! as a thread taking pictures off the renderer's frame would.

use anyhow::{Context as _, Result, bail};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::AnyThread as _;
use objc2_core_foundation::CFRetained;
use objc2_core_video::{CVPixelBuffer, CVPixelBufferGetIOSurface};
use objc2_metal::{
    MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandQueue, MTLCreateSystemDefaultDevice,
    MTLDevice, MTLPixelFormat, MTLTexture, MTLTextureDescriptor, MTLTextureUsage,
};
use objc2_metal_performance_shaders::{MPSImageBilinearScale, MPSImageLanczosScale, MPSUnaryImageKernel};

use super::frame::Size;
use super::vt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Lanczos,
    Bilinear,
}

pub struct Scaler {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    kernel: Retained<MPSUnaryImageKernel>,
}

impl Scaler {
    pub fn new(filter: Filter) -> Result<Scaler> {
        let device = MTLCreateSystemDefaultDevice().context("this Mac has no Metal device")?;
        let queue = device
            .newCommandQueue()
            .context("Metal won't make a command queue")?;
        // SAFETY: a live device, which the kernel is made for.
        let kernel = unsafe {
            match filter {
                Filter::Lanczos => Retained::into_super(Retained::into_super(
                    MPSImageLanczosScale::initWithDevice(MPSImageLanczosScale::alloc(), &device),
                )),
                Filter::Bilinear => Retained::into_super(Retained::into_super(
                    MPSImageBilinearScale::initWithDevice(MPSImageBilinearScale::alloc(), &device),
                )),
            }
        };
        Ok(Scaler {
            device,
            queue,
            kernel,
        })
    }

    /// A texture of `buffer`'s `IOSurface`, read or written by the GPU in place.
    fn texture(&self, buffer: &CVPixelBuffer) -> Result<Retained<ProtocolObject<dyn MTLTexture>>> {
        let surface = CVPixelBufferGetIOSurface(Some(buffer)).context("a buffer with no IOSurface")?;
        let (width, height) = (surface.width(), surface.height());
        // SAFETY: a two-dimensional blue-first texture of the surface's own size, unmipmapped.
        let descriptor = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::BGRA8Unorm,
                width,
                height,
                false,
            )
        };
        descriptor.setUsage(MTLTextureUsage::ShaderRead | MTLTextureUsage::ShaderWrite);
        self.device
            .newTextureWithDescriptor_iosurface_plane(&descriptor, &surface, 0)
            .context("Metal won't make a texture of an IOSurface")
    }

    /// `source` scaled into a new buffer of `size`, on its own `IOSurface`.
    pub fn scale(&self, source: &CVPixelBuffer, size: Size) -> Result<CFRetained<CVPixelBuffer>> {
        let scaled = vt::surface(size)?;
        let (from, into) = (self.texture(source)?, self.texture(&scaled)?);
        let commands = self
            .queue
            .commandBuffer()
            .context("Metal won't make a command buffer")?;
        // SAFETY: both textures live until the command buffer has completed, which is waited
        // for below; with no scale transform the kernel scales the whole source to the whole
        // destination.
        unsafe {
            self.kernel
                .encodeToCommandBuffer_sourceTexture_destinationTexture(&commands, &from, &into);
        }
        commands.commit();
        commands.waitUntilCompleted();
        if commands.status() != MTLCommandBufferStatus::Completed {
            bail!("Metal didn't scale a picture: {:?}", commands.error());
        }
        Ok(scaled)
    }
}
