#include <metal_stdlib>
using namespace metal;

/// The terminal's shaders (`TerminalGPU`), compiled as the app is built: each instance a quad in
/// the grid's pixels, placed by the uniforms' scale and origin in the drawable's pixels; colours
/// premultiplied.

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
};

struct Out {
    float4 position [[position]];
    float2 uv;
    float4 color;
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
    return out;
}

/// A glyph from the mask atlas, tinted with its colour.
fragment float4 mask_fragment(Out in [[stage_in]],
                              texture2d<float> mask [[texture(0)]],
                              sampler s [[sampler(0)]]) {
    float2 size = float2(mask.get_width(), mask.get_height());
    float a = mask.sample(s, in.uv / size).r * in.color.a;
    return float4(in.color.rgb * a, a);
}

/// A glyph from the colour atlas, in its own colours at its alpha.
fragment float4 color_fragment(Out in [[stage_in]],
                               texture2d<float> colors [[texture(0)]],
                               sampler s [[sampler(0)]]) {
    float2 size = float2(colors.get_width(), colors.get_height());
    return colors.sample(s, in.uv / size) * in.color.a;
}
