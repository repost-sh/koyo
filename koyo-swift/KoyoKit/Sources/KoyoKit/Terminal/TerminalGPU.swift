import Metal
import os

/// What every terminal's drawing shares on the GPU: the device, one command queue, the two
/// pipelines (solid rectangles; glyphs from an atlas, tinted from a mask or in their own colours)
/// and the sampler that reads the atlases, trilinear so a glyph scaled down by a pinch reads from
/// the atlas's smaller levels and stays steady. Made once, the first time a terminal draws.
@MainActor
final class TerminalGPU {
    static let shared = TerminalGPU()

    let device: any MTLDevice
    let queue: any MTLCommandQueue
    let rects: any MTLRenderPipelineState
    let glyphs: any MTLRenderPipelineState
    let sampler: any MTLSamplerState
    /// The format every terminal's drawable is in.
    static let format = MTLPixelFormat.bgra8Unorm

    private init?() {
        guard let device = MTLCreateSystemDefaultDevice(), let queue = device.makeCommandQueue()
        else { return nil }
        do {
            let library = try device.makeLibrary(source: Self.shaders, options: nil)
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
                fragment: "glyph_fragment"
            )
        } catch {
            Logger(subsystem: "codes.koyo.phone", category: "render")
                .error(
                    "the terminal's shaders didn't build: \(String(describing: error), privacy: .public)"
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

    /// The shaders: each instance a quad in the grid's pixels, placed by the uniforms' scale and
    /// origin in the drawable's pixels; colours premultiplied.
    private static let shaders = """
        #include <metal_stdlib>
        using namespace metal;

        struct Uniforms {
            float2 viewport;
            float2 origin;
            float scale;
        };

        struct Rect {
            float4 frame;
            uchar4 color;
        };

        struct Glyph {
            float4 frame;
            float4 atlas;
            uchar4 color;
            uint colored;
        };

        struct Out {
            float4 position [[position]];
            float2 uv;
            float4 color;
            uint colored [[flat]];
        };

        static float4 place(float2 corner, float4 frame, constant Uniforms &u) {
            float2 at = u.origin + (frame.xy + corner * frame.zw) * u.scale;
            return float4(at / u.viewport * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
        }

        vertex Out rect_vertex(uint v [[vertex_id]], uint i [[instance_id]],
                               constant Uniforms &u [[buffer(0)]],
                               const device Rect *rects [[buffer(1)]]) {
            Rect r = rects[i];
            float2 corner = float2(float(v & 1), float(v >> 1));
            Out out;
            out.position = place(corner, r.frame, u);
            float4 c = float4(r.color) / 255.0;
            out.color = float4(c.rgb * c.a, c.a);
            out.uv = float2(0.0);
            out.colored = 0;
            return out;
        }

        fragment float4 rect_fragment(Out in [[stage_in]]) {
            return in.color;
        }

        vertex Out glyph_vertex(uint v [[vertex_id]], uint i [[instance_id]],
                                constant Uniforms &u [[buffer(0)]],
                                const device Glyph *glyphs [[buffer(1)]]) {
            Glyph g = glyphs[i];
            float2 corner = float2(float(v & 1), float(v >> 1));
            Out out;
            out.position = place(corner, g.frame, u);
            out.uv = g.atlas.xy + corner * g.atlas.zw;
            out.color = float4(g.color) / 255.0;
            out.colored = g.colored;
            return out;
        }

        fragment float4 glyph_fragment(Out in [[stage_in]],
                                       texture2d<float> mask [[texture(0)]],
                                       texture2d<float> colors [[texture(1)]],
                                       sampler s [[sampler(0)]]) {
            if (in.colored != 0) {
                float2 size = float2(colors.get_width(), colors.get_height());
                return colors.sample(s, in.uv / size) * in.color.a;
            }
            float2 size = float2(mask.get_width(), mask.get_height());
            float a = mask.sample(s, in.uv / size).r * in.color.a;
            return float4(in.color.rgb * a, a);
        }
        """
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

/// A glyph: where it's drawn in the grid's pixels, where it is in its atlas in texels, its colour
/// (a mask's tint, or a coloured glyph's alpha), and whether it's from the colour atlas.
struct GlyphInstance {
    var frame: SIMD4<Float>
    var atlas: SIMD4<Float>
    var color: SIMD4<UInt8>
    var colored: UInt32
}
