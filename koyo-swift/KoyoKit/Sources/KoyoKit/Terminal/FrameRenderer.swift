import Metal
import UIKit

/// Draws a terminal's frame on the GPU, as the Mac and Ghostty draw theirs: each cell an instance,
/// its background, its glyph from the font's atlas (box drawing, blocks and Powerline as the
/// core's sprites, so they meet across cells), its underline in its style, strikethrough and
/// overline, then the selection and the cursor. A row's instances are kept until its stamp moves,
/// so a frame that changed one row builds one row. Instances are in the grid's pixels; the draw
/// scales them, so the same drawing fills a page, a card, or anything a pinch passes through.
@MainActor
final class FrameRenderer {
    /// A row's instances, built for the reading of it its stamp names.
    private struct Built {
        var stamp: UInt64
        var under: [RectInstance] = []
        var glyphs: [GlyphInstance] = []
        var over: [RectInstance] = []
    }

    /// What every row was built for: the atlas, as it stood, and the frame's own colours.
    private struct Basis: Equatable {
        let atlas: ObjectIdentifier
        let generation: Int
        let foreground: RGB
        let background: RGB
        let selection: SIMD4<UInt8>
        let cols: Int
    }

    private(set) var atlas: GlyphAtlas
    private var rows: [Built] = []
    private var basis: Basis?

    init(atlas: GlyphAtlas) {
        self.atlas = atlas
    }

    /// Draws with `atlas` from now on.
    func use(_ atlas: GlyphAtlas) {
        guard atlas !== self.atlas else { return }
        self.atlas = atlas
        rows = []
    }

    /// The grid's size in its own pixels.
    func extent(of frame: TerminalFrame) -> CGSize {
        CGSize(
            width: frame.cols * atlas.metrics.widthPx,
            height: frame.rows * atlas.metrics.heightPx
        )
    }

    /// Encodes `frame` into `target`, its grid's pixels `scale` of the target's from the top
    /// left, the rest of the target in the frame's own background.
    func encode(
        _ frame: TerminalFrame,
        into target: any MTLTexture,
        on buffer: any MTLCommandBuffer,
        scale: CGFloat,
        selection: SIMD4<UInt8>,
        gpu: TerminalGPU
    ) {
        build(frame, selection: selection)
        var under: [RectInstance] = []
        var glyphs: [GlyphInstance] = []
        var over: [RectInstance] = []
        for row in rows {
            under.append(contentsOf: row.under)
            glyphs.append(contentsOf: row.glyphs)
            over.append(contentsOf: row.over)
        }
        over.append(contentsOf: cursor(frame))
        atlas.prepare(buffer)
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = target
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].storeAction = .store
        pass.colorAttachments[0].clearColor = frame.background.clear
        guard let encoder = buffer.makeRenderCommandEncoder(descriptor: pass) else { return }
        var uniforms = TerminalUniforms(
            viewport: SIMD2(Float(target.width), Float(target.height)),
            origin: .zero,
            scale: Float(scale)
        )
        encoder.setVertexBytes(&uniforms, length: MemoryLayout<TerminalUniforms>.stride, index: 0)
        draw(under, pipeline: gpu.rects, encoder, gpu)
        encoder.setFragmentTexture(atlas.mask, index: 0)
        encoder.setFragmentTexture(atlas.colors, index: 1)
        encoder.setFragmentSamplerState(gpu.sampler, index: 0)
        draw(glyphs, pipeline: gpu.glyphs, encoder, gpu)
        draw(over, pipeline: gpu.rects, encoder, gpu)
        encoder.endEncoding()
    }

    private func draw<Instance>(
        _ instances: [Instance],
        pipeline: any MTLRenderPipelineState,
        _ encoder: any MTLRenderCommandEncoder,
        _ gpu: TerminalGPU
    ) {
        guard !instances.isEmpty else { return }
        let length = instances.count * MemoryLayout<Instance>.stride
        let buffer = instances.withUnsafeBytes { raw in
            raw.baseAddress.flatMap {
                gpu.device.makeBuffer(bytes: $0, length: length, options: .storageModeShared)
            }
        }
        guard let buffer else { return }
        encoder.setRenderPipelineState(pipeline)
        encoder.setVertexBuffer(buffer, offset: 0, index: 1)
        encoder.drawPrimitives(
            type: .triangleStrip,
            vertexStart: 0,
            vertexCount: 4,
            instanceCount: instances.count
        )
    }

    /// Builds again the rows whose stamp moved, or every row when what they were built for did.
    private func build(_ frame: TerminalFrame, selection: SIMD4<UInt8>) {
        let basis = Basis(
            atlas: ObjectIdentifier(atlas),
            generation: atlas.generation,
            foreground: frame.foreground,
            background: frame.background,
            selection: selection,
            cols: frame.cols
        )
        if basis != self.basis || rows.count != frame.lines.count {
            rows = frame.lines.map { _ in Built(stamp: .max) }
            self.basis = basis
        }
        for (index, line) in frame.lines.enumerated() where rows[index].stamp != line.stamp {
            rows[index] = build(line, at: index, frame: frame, selection: selection)
        }
        if atlas.generation != basis.generation {
            build(frame, selection: selection)
        }
    }

    private func build(
        _ row: TerminalFrame.Row,
        at index: Int,
        frame: TerminalFrame,
        selection: SIMD4<UInt8>
    ) -> Built {
        let metrics = atlas.metrics
        let (width, height) = (Float(metrics.widthPx), Float(metrics.heightPx))
        let top = Float(index) * height
        var built = Built(stamp: row.stamp)
        for run in row.runs {
            let inverse = run.attributes.contains(.inverse)
            let foreground =
                (inverse ? run.background : run.foreground)
                ?? (inverse ? frame.background : frame.foreground)
            let background = inverse ? (run.foreground ?? frame.foreground) : run.background
            let left = Float(run.first) * width
            let span = SIMD4(left, top, Float(run.cells.count) * width, height)
            if let background {
                built.under.append(RectInstance(frame: span, color: background.rgba(255)))
            }
            if run.attributes.contains(.selected) {
                built.under.append(RectInstance(frame: span, color: selection))
            }
            let alpha: UInt8 = run.attributes.contains(.faint) ? 128 : 255
            if !run.attributes.contains(.invisible) {
                glyphs(of: run, top: top, color: foreground.rgba(alpha), into: &built.glyphs)
            }
            let line = (run.underlineColor ?? foreground).rgba(alpha)
            decorate(run, span: span, underline: line, color: foreground.rgba(alpha), into: &built)
        }
        return built
    }

    private func glyphs(
        of run: TerminalFrame.Run,
        top: Float,
        color: SIMD4<UInt8>,
        into glyphs: inout [GlyphInstance]
    ) {
        let width = Float(atlas.metrics.widthPx)
        let bold = run.attributes.contains(.bold)
        let italic = run.attributes.contains(.italic)
        for (offset, cell) in run.cells.enumerated() where !cell.text.isEmpty && cell.text != " " {
            let key = GlyphAtlas.Key(
                text: cell.text,
                bold: bold,
                italic: italic,
                cells: cell.wide ? 2 : 1
            )
            let entry = atlas.entry(key)
            guard entry.texels.width > 0 else { continue }
            let x = Float(run.first + offset) * width + Float(entry.offset.x)
            let y = top + Float(entry.offset.y)
            let texels = entry.texels
            glyphs.append(
                GlyphInstance(
                    frame: SIMD4(x, y, Float(texels.width), Float(texels.height)),
                    atlas: SIMD4(
                        Float(texels.minX),
                        Float(texels.minY),
                        Float(texels.width),
                        Float(texels.height)
                    ),
                    color: entry.colored ? SIMD4(255, 255, 255, color.w) : color,
                    colored: entry.colored ? 1 : 0
                )
            )
        }
    }

    /// The run's underline in its style, its strikethrough and its overline, as the Mac places
    /// them: the underline at the font's, a double one a stroke's width apart above it, the
    /// strikethrough at two thirds of the way down to the baseline, the overline at the top.
    private func decorate(
        _ run: TerminalFrame.Run,
        span: SIMD4<Float>,
        underline: SIMD4<UInt8>,
        color: SIMD4<UInt8>,
        into built: inout Built
    ) {
        let metrics = atlas.metrics
        let pixels = Float(atlas.scale)
        let stroke = max(1, (Float(metrics.stroke) * pixels).rounded())
        let under = (Float(metrics.underline) * pixels).rounded()
        let line = { (y: Float) in SIMD4(span.x, span.y + y, span.z, stroke) }
        switch run.underline {
        case .none:
            break
        case .single:
            built.over.append(RectInstance(frame: line(under), color: underline))
        case .double:
            built.over.append(RectInstance(frame: line(under), color: underline))
            built.over.append(RectInstance(frame: line(under - stroke * 2), color: underline))
        case .curly, .dotted, .dashed:
            let entry = atlas.underline(run.underline)
            let texels = entry.texels
            guard texels.width > 0 else { break }
            let width = Float(metrics.widthPx)
            for cell in 0..<run.cells.count {
                built.glyphs.append(
                    GlyphInstance(
                        frame: SIMD4(
                            span.x + Float(cell) * width + Float(entry.offset.x),
                            span.y + Float(entry.offset.y),
                            Float(texels.width),
                            Float(texels.height)
                        ),
                        atlas: SIMD4(
                            Float(texels.minX),
                            Float(texels.minY),
                            Float(texels.width),
                            Float(texels.height)
                        ),
                        color: underline,
                        colored: 0
                    )
                )
            }
        }
        if run.attributes.contains(.strikethrough) {
            built.over.append(
                RectInstance(
                    frame: line((Float(metrics.ascent) * pixels * 0.65).rounded()),
                    color: color
                )
            )
        }
        if run.attributes.contains(.overline) {
            built.over.append(RectInstance(frame: line(0), color: color))
        }
    }

    /// The cursor in its shape: a block over the cell's text at six tenths, a bar, an underline,
    /// or a hollow block.
    private func cursor(_ frame: TerminalFrame) -> [RectInstance] {
        guard let cursor = frame.cursor, cursor.visible else { return [] }
        let metrics = atlas.metrics
        let (width, height) = (Float(metrics.widthPx), Float(metrics.heightPx))
        let (x, y) = (Float(cursor.col) * width, Float(cursor.row) * height)
        let color = frame.cursorColor ?? frame.foreground
        let thick = max(1, (width / 6).rounded())
        switch cursor.shape {
        case .block:
            return [RectInstance(frame: SIMD4(x, y, width, height), color: color.rgba(153))]
        case .bar:
            return [RectInstance(frame: SIMD4(x, y, thick, height), color: color.rgba(255))]
        case .underline:
            return [
                RectInstance(
                    frame: SIMD4(x, y + height - thick, width, thick),
                    color: color.rgba(255)
                )
            ]
        case .hollowBlock:
            let edge = max(1, (thick / 2).rounded())
            return [
                SIMD4(x, y, width, edge),
                SIMD4(x, y + height - edge, width, edge),
                SIMD4(x, y, edge, height),
                SIMD4(x + width - edge, y, edge, height),
            ].map { RectInstance(frame: $0, color: color.rgba(255)) }
        }
    }
}

extension RGB {
    var cgColor: CGColor {
        CGColor(
            srgbRed: CGFloat(red) / 255,
            green: CGFloat(green) / 255,
            blue: CGFloat(blue) / 255,
            alpha: 1
        )
    }

    /// The colour as an instance carries it, at `alpha`.
    func rgba(_ alpha: UInt8) -> SIMD4<UInt8> {
        SIMD4(red, green, blue, alpha)
    }

    /// The colour a drawable is cleared to.
    var clear: MTLClearColor {
        MTLClearColor(
            red: Double(red) / 255,
            green: Double(green) / 255,
            blue: Double(blue) / 255,
            alpha: 1
        )
    }
}
