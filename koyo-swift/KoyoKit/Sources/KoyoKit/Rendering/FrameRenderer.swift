import KoyoPhone
import KoyoWire
import Metal
import UIKit

/// Draws a terminal's frame on the GPU, as the Mac and Ghostty draw theirs: each cell an instance,
/// its background, its glyph from the font's atlas (box drawing, blocks and Powerline as the core's
/// sprites, so they meet across cells), its underline in its style, strikethrough and overline,
/// then the selection and the cursor (`CursorLook`), the glyph under a block cursor drawn over it
/// in the frame's own background, as the Mac draws it. A row's instances are kept until its stamp
/// moves, so a frame that changed one row builds one row. Instances are in the grid's pixels, which
/// are the drawable's. They go to the GPU in one buffer a frame, from a ring of them
/// (`InstanceRing`).
@MainActor
final class FrameRenderer {
    /// A row's instances, built for the reading of it its stamp names.
    private struct Built {
        var stamp: UInt64
        var under: [RectInstance] = []
        var glyphs: [GlyphInstance] = []
        /// Its colour glyphs, from the colour atlas.
        var colored: [GlyphInstance] = []
        var over: [RectInstance] = []
    }

    /// What every row was built for: the atlas, as it stood, and the frame's own colours.
    private struct Basis: Equatable {
        let atlas: ObjectIdentifier
        let generation: Int
        let foreground: RGB
        let background: RGB
        let standing: TerminalGround
        let selection: SelectionLook
        let cols: Int
    }

    private(set) var atlas: GlyphAtlas
    private let gpu: TerminalGPU
    private let ring: InstanceRing
    private var rows: [Built] = []
    private var basis: Basis?

    init(atlas: GlyphAtlas, gpu: TerminalGPU) {
        self.atlas = atlas
        self.gpu = gpu
        ring = InstanceRing(device: gpu.device)
    }

    /// Draws with `atlas` from now on.
    func use(_ atlas: GlyphAtlas) {
        guard atlas !== self.atlas else { return }
        self.atlas = atlas
        rows = []
    }

    /// Encodes `frame` into `target`, its grid's pixels the target's from the top left, the rest
    /// of the target in the ground it stands on, as `look` says.
    func encode(
        _ frame: TerminalFrame,
        as look: FrameLook,
        into target: any MTLTexture,
        on buffer: any MTLCommandBuffer
    ) {
        build(frame, on: look.standing, selection: look.selection)
        let cursor = cursor(frame, look.cursor)
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = target
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].storeAction = .store
        pass.colorAttachments[0].clearColor = look.standing.color.clear
        guard let encoder = buffer.makeRenderCommandEncoder(descriptor: pass) else { return }
        defer { encoder.endEncoding() }
        let layout = Layout(rows, cursor: cursor)
        guard let instances = ring.take(layout.length, for: buffer) else { return }
        write(into: instances.contents(), layout, cursor: cursor)
        var uniforms = TerminalUniforms(
            viewport: SIMD2(Float(target.width), Float(target.height)),
            origin: .zero
        )
        encoder.setVertexBytes(&uniforms, length: MemoryLayout<TerminalUniforms>.stride, index: 0)
        encoder.setVertexBuffer(instances, offset: 0, index: 1)
        encoder.setFragmentSamplerState(gpu.sampler, index: 0)
        draw(layout.under, pipeline: gpu.rects, encoder)
        encoder.setFragmentTexture(atlas.mask.texture, index: 0)
        draw(layout.glyphs, pipeline: gpu.glyphs, encoder)
        if let colors = atlas.colors {
            encoder.setFragmentTexture(colors.texture, index: 0)
            draw(layout.colored, pipeline: gpu.colored, encoder)
        }
        draw(layout.over, pipeline: gpu.rects, encoder)
        encoder.setFragmentTexture(atlas.mask.texture, index: 0)
        draw(layout.onCursor, pipeline: gpu.glyphs, encoder)
        if let colors = atlas.colors {
            encoder.setFragmentTexture(colors.texture, index: 0)
            draw(layout.coloredOnCursor, pipeline: gpu.colored, encoder)
        }
    }

    /// Where each kind of instance sits in a frame's buffer, in turn: its first byte and how
    /// many there are.
    private struct Layout {
        typealias Span = (offset: Int, instances: Int)
        let under: Span
        let glyphs: Span
        let colored: Span
        let over: Span
        /// The glyph under a block cursor, drawn over it.
        let onCursor: Span
        let coloredOnCursor: Span
        let length: Int

        init(_ rows: [Built], cursor: Built) {
            let rect = MemoryLayout<RectInstance>.stride
            let glyph = MemoryLayout<GlyphInstance>.stride
            let aligned = { (bytes: Int) in (bytes + 255) / 256 * 256 }
            under = (0, rows.reduce(0) { $0 + $1.under.count })
            glyphs = (aligned(under.instances * rect), rows.reduce(0) { $0 + $1.glyphs.count })
            colored = (
                aligned(glyphs.offset + glyphs.instances * glyph),
                rows.reduce(0) { $0 + $1.colored.count }
            )
            over = (
                aligned(colored.offset + colored.instances * glyph),
                rows.reduce(cursor.over.count) { $0 + $1.over.count }
            )
            onCursor = (aligned(over.offset + over.instances * rect), cursor.glyphs.count)
            coloredOnCursor = (
                aligned(onCursor.offset + onCursor.instances * glyph), cursor.colored.count
            )
            length = coloredOnCursor.offset + coloredOnCursor.instances * glyph
        }
    }

    /// Writes every row's instances, then the cursor's, where `layout` puts them in `base`.
    private func write(into base: UnsafeMutableRawPointer, _ layout: Layout, cursor: Built) {
        var under = base + layout.under.offset
        var glyphs = base + layout.glyphs.offset
        var colored = base + layout.colored.offset
        var over = base + layout.over.offset
        for row in rows {
            under = Self.copy(row.under, to: under)
            glyphs = Self.copy(row.glyphs, to: glyphs)
            colored = Self.copy(row.colored, to: colored)
            over = Self.copy(row.over, to: over)
        }
        _ = Self.copy(cursor.over, to: over)
        _ = Self.copy(cursor.glyphs, to: base + layout.onCursor.offset)
        _ = Self.copy(cursor.colored, to: base + layout.coloredOnCursor.offset)
    }

    /// Copies `instances` to `at`; where the next go.
    private static func copy<Instance>(
        _ instances: [Instance],
        to at: UnsafeMutableRawPointer
    ) -> UnsafeMutableRawPointer {
        instances.withUnsafeBytes { raw in
            if let source = raw.baseAddress { at.copyMemory(from: source, byteCount: raw.count) }
            return at + raw.count
        }
    }

    private func draw(
        _ span: Layout.Span,
        pipeline: any MTLRenderPipelineState,
        _ encoder: any MTLRenderCommandEncoder
    ) {
        guard span.instances > 0 else { return }
        encoder.setRenderPipelineState(pipeline)
        encoder.setVertexBufferOffset(span.offset, index: 1)
        encoder.drawPrimitives(
            type: .triangleStrip,
            vertexStart: 0,
            vertexCount: 4,
            instanceCount: span.instances
        )
    }

    /// Builds again the rows whose stamp moved, or every row when what they were built for did.
    private func build(
        _ frame: TerminalFrame,
        on standing: TerminalGround,
        selection: SelectionLook
    ) {
        let basis = Basis(
            atlas: ObjectIdentifier(atlas),
            generation: atlas.generation,
            foreground: frame.foreground,
            background: frame.background,
            standing: standing,
            selection: selection,
            cols: frame.cols
        )
        if basis != self.basis || rows.count != frame.lines.count {
            rows = frame.lines.map { _ in Built(stamp: .max) }
            self.basis = basis
        }
        for (index, line) in frame.lines.enumerated() where rows[index].stamp != line.stamp {
            rows[index] = build(line, at: index, of: frame, on: standing, selection: selection)
        }
        if atlas.generation != basis.generation {
            build(frame, on: standing, selection: selection)
        }
    }

    private func build(
        _ row: TerminalFrame.Row,
        at index: Int,
        of frame: TerminalFrame,
        on standing: TerminalGround,
        selection: SelectionLook
    ) -> Built {
        let metrics = atlas.metrics
        let (width, height) = (Float(metrics.widthPx), Float(metrics.heightPx))
        let top = Float(index) * height
        var built = Built(stamp: row.stamp)
        if standing.bare != standing.color {
            let whole = SIMD4(0, top, Float(frame.cols) * width, height)
            built.under.append(RectInstance(frame: whole, color: standing.bare.rgba(255)))
        }
        for run in row.runs {
            let inverse = run.attributes.contains(.inverse)
            let own =
                (inverse ? run.background : run.foreground)
                ?? (inverse ? frame.background : frame.foreground)
            let left = Float(run.first) * width
            let span = SIMD4(left, top, Float(run.cells.count) * width, height)
            if let background = run.painted(frame.foreground) {
                built.under.append(RectInstance(frame: span, color: background.rgba(255)))
            }
            let selected = run.attributes.contains(.selected)
            if selected {
                built.under.append(RectInstance(frame: span, color: selection.ground))
            }
            let foreground = selected ? selection.text ?? own : own
            let alpha: UInt8 = run.attributes.contains(.faint) ? 128 : 255
            if !run.attributes.contains(.invisible) {
                glyphs(of: run, top: top, color: foreground.rgba(alpha), into: &built)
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
        into built: inout Built
    ) {
        for offset in run.cells.indices {
            glyph(of: run, at: offset, top: top, color: color, into: &built)
        }
    }

    /// The glyph of `run`'s cell at `offset`, in `color`, unless it's blank.
    private func glyph(
        of run: TerminalFrame.Run,
        at offset: Int,
        top: Float,
        color: SIMD4<UInt8>,
        into built: inout Built
    ) {
        let cell = run.cells[offset]
        guard !cell.text.isEmpty, cell.text != " " else { return }
        let key = GlyphAtlas.Key(
            text: cell.text,
            bold: run.attributes.contains(.bold),
            italic: run.attributes.contains(.italic),
            cells: cell.wide ? 2 : 1
        )
        let entry = atlas.entry(key)
        let texels = entry.texels
        guard texels.width > 0 else { return }
        let x = Float(run.first + offset) * Float(atlas.metrics.widthPx) + Float(entry.offset.x)
        let y = top + Float(entry.offset.y)
        let glyph = GlyphInstance(
            frame: SIMD4(x, y, Float(texels.width), Float(texels.height)),
            atlas: SIMD4(
                Float(texels.minX),
                Float(texels.minY),
                Float(texels.width),
                Float(texels.height)
            ),
            color: entry.colored ? SIMD4(255, 255, 255, color.w) : color
        )
        if entry.colored { built.colored.append(glyph) } else { built.glyphs.append(glyph) }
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
                        color: underline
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

    /// The cursor as `look` says, in the Mac's way: with the keys, in its shape, a block solid and
    /// the glyph under it in the frame's own background, a bar or an underline; nothing while its
    /// blink is off; without the keys, or as a program asks, a hollow block. As wide as a wide
    /// character.
    private func cursor(_ frame: TerminalFrame, _ look: CursorLook) -> Built {
        var built = Built(stamp: 0)
        guard let cursor = frame.cursor, cursor.visible, look != .off else { return built }
        let metrics = atlas.metrics
        let (width, height) = (Float(metrics.widthPx), Float(metrics.heightPx))
        let (x, y) = (Float(cursor.col) * width, Float(cursor.row) * height)
        let under = cell(at: cursor, in: frame)
        let wide = under.map { $0.run.cells[$0.offset].wide } ?? false
        let across = wide ? width * 2 : width
        let color = (frame.cursorColor ?? frame.foreground).rgba(255)
        let thick = max(1, (width / 6).rounded())
        let shape: TerminalFrame.Cursor.Shape = look == .hollow ? .hollowBlock : cursor.shape
        switch shape {
        case .block:
            built.over = [RectInstance(frame: SIMD4(x, y, across, height), color: color)]
            if let under {
                let background = frame.background.rgba(255)
                glyph(of: under.run, at: under.offset, top: y, color: background, into: &built)
            }
        case .bar:
            built.over = [RectInstance(frame: SIMD4(x, y, thick, height), color: color)]
        case .underline:
            built.over = [
                RectInstance(frame: SIMD4(x, y + height - thick, across, thick), color: color)
            ]
        case .hollowBlock:
            let edge = max(1, (thick / 2).rounded())
            built.over = [
                SIMD4(x, y, across, edge),
                SIMD4(x, y + height - edge, across, edge),
                SIMD4(x, y, edge, height),
                SIMD4(x + across - edge, y, edge, height),
            ].map { RectInstance(frame: $0, color: color) }
        }
        return built
    }

    /// The run and the place in it of the cell `cursor` is on, if a run holds it.
    private func cell(
        at cursor: TerminalFrame.Cursor,
        in frame: TerminalFrame
    ) -> (run: TerminalFrame.Run, offset: Int)? {
        guard frame.lines.indices.contains(cursor.row) else { return nil }
        for run in frame.lines[cursor.row].runs {
            let offset = cursor.col - run.first
            if run.cells.indices.contains(offset) { return (run, offset) }
        }
        return nil
    }
}

/// How a frame is drawn besides what it says itself: what it stands on, its selected text and its
/// cursor.
struct FrameLook: Equatable {
    let standing: TerminalGround
    let selection: SelectionLook
    let cursor: CursorLook
}

/// How the cursor shows: in its shape while the terminal has the keys, gone while its blink is
/// off, and a hollow block while the terminal doesn't have them, as the Mac shows it.
enum CursorLook: Equatable {
    case shown
    case off
    case hollow
}

/// How selected text is drawn: on the theme's selection ground, in its selected text's colour, as
/// the Mac draws it; in its own colour where the theme says none.
struct SelectionLook: Equatable {
    let ground: SIMD4<UInt8>
    let text: RGB?
}
