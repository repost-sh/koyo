import KoyoPhone
import Metal
import os

/// What every terminal's drawing shares on the GPU: the device, one command queue, the three
/// pipelines (solid rectangles; glyphs from the mask atlas, tinted; glyphs from the colour atlas,
/// in their own colours) and the sampler that reads the atlases, trilinear so a glyph scaled down
/// by a pinch reads from the atlas's smaller levels and stays steady. Its shaders are compiled as
/// the app is built (`Shaders.metal`), and it's made off the main thread as the app starts
/// (`warm`), so the first terminal draws at once.
final class TerminalGPU: Sendable {
    static let shared = TerminalGPU()

    let device: any MTLDevice
    let queue: any MTLCommandQueue
    let rects: any MTLRenderPipelineState
    let glyphs: any MTLRenderPipelineState
    let colored: any MTLRenderPipelineState
    let sampler: any MTLSamplerState
    /// The format every terminal's drawable is in.
    static let format = MTLPixelFormat.bgra8Unorm

    /// Makes what every terminal shares, off the main thread, as the app starts: whoever asks for
    /// it first after that finds it made, and one asking sooner waits for it.
    static func warm() {
        Task.detached(priority: .userInitiated) { _ = shared }
    }

    private init?() {
        guard let device = MTLCreateSystemDefaultDevice(), let queue = device.makeCommandQueue()
        else { return nil }
        do {
            let library = try device.makeDefaultLibrary(bundle: .module)
            rects = try Self.pipeline(
                device,
                library,
                vertex: "rect_vertex",
                fragment: "rect_fragment"
            )
            glyphs = try Self.pipeline(
                device,
                library,
                vertex: "glyph_vertex",
                fragment: "mask_fragment"
            )
            colored = try Self.pipeline(
                device,
                library,
                vertex: "glyph_vertex",
                fragment: "color_fragment"
            )
        } catch {
            Diagnostics.logger("render")
                .error(
                    "the terminal's shaders didn't load: \(String(describing: error), privacy: .public)"
                )
            return nil
        }
        let sampling = MTLSamplerDescriptor()
        sampling.minFilter = .linear
        sampling.magFilter = .linear
        sampling.mipFilter = .linear
        sampling.sAddressMode = .clampToEdge
        sampling.tAddressMode = .clampToEdge
        guard let sampler = device.makeSamplerState(descriptor: sampling) else { return nil }
        self.device = device
        self.queue = queue
        self.sampler = sampler
    }

    private static func pipeline(
        _ device: any MTLDevice,
        _ library: any MTLLibrary,
        vertex: String,
        fragment: String
    ) throws -> any MTLRenderPipelineState {
        let descriptor = MTLRenderPipelineDescriptor()
        descriptor.vertexFunction = library.makeFunction(name: vertex)
        descriptor.fragmentFunction = library.makeFunction(name: fragment)
        let attachment = descriptor.colorAttachments[0]
        attachment?.pixelFormat = format
        attachment?.isBlendingEnabled = true
        attachment?.sourceRGBBlendFactor = .one
        attachment?.sourceAlphaBlendFactor = .one
        attachment?.destinationRGBBlendFactor = .oneMinusSourceAlpha
        attachment?.destinationAlphaBlendFactor = .oneMinusSourceAlpha
        return try device.makeRenderPipelineState(descriptor: descriptor)
    }
}

/// The uniforms of a draw, as the shaders read them.
struct TerminalUniforms {
    var viewport: SIMD2<Float>
    var origin: SIMD2<Float>
    var scale: Float
}

/// A solid rectangle in the grid's pixels, in a colour with its alpha.
struct RectInstance {
    var frame: SIMD4<Float>
    var color: SIMD4<UInt8>
}

/// A glyph: where it's drawn in the grid's pixels, where it is in its atlas in texels, and its
/// colour: a mask's tint, or a colour glyph's alpha.
struct GlyphInstance {
    var frame: SIMD4<Float>
    var atlas: SIMD4<Float>
    var color: SIMD4<UInt8>
}
