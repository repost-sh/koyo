import Foundation
import Metal
import Testing
import UIKit

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// The renderer on the GPU: block elements fill their cells, so rows of them meet with no gap,
/// as Claude Code's avatar needs; and the glyph atlas it draws from starts small and grows as
/// glyphs fill it, each staying where it was placed, with no colour atlas until a colour glyph.
@MainActor
struct RendererTests {
    @Test func blockElementsMeetWithoutAGapBetweenRows() throws {
        let gpu = try #require(TerminalGPU.shared)
        let atlas = try #require(GlyphAtlas.of(pointSize: 13, scale: 3, device: gpu.device))
        let frame = try TerminalFrame(
            packed: Self.packed(
                cols: 3,
                rows: [
                    "\u{2590}\u{259B}\u{2588}", "\u{259D}\u{259C}\u{2588}",
                    "\u{2580}\u{2584}\u{2588}",
                ]
            )
        )
        let target = try Self.drawn(frame, cols: frame.cols, rows: frame.rows, with: atlas, on: gpu)
        var pixels = [UInt8](repeating: 0, count: target.width * target.height * 4)
        target.getBytes(
            &pixels,
            bytesPerRow: target.width * 4,
            from: MTLRegionMake2D(0, 0, target.width, target.height),
            mipmapLevel: 0
        )
        let column = atlas.metrics.widthPx * 2 + atlas.metrics.widthPx / 2
        let lit = (0..<target.height).map { y in pixels[(y * target.width + column) * 4 + 1] > 250 }
        let darkInColumn = lit.filter { !$0 }.count
        #expect(darkInColumn == 0, "the full blocks' column has \(darkInColumn) dark rows")
        let half = atlas.metrics.heightPx + atlas.metrics.heightPx / 2 - 1
        let right = (0..<half).map { y in
            pixels[(y * target.width + atlas.metrics.widthPx * 3 / 4) * 4 + 1] > 250
        }
        let darkUnderHalf = right.filter { !$0 }.count
        #expect(
            darkUnderHalf == 0,
            "a right half meets the quadrant under it with \(darkUnderHalf) dark rows"
        )
    }

    @Test func theMaskGrowsKeepingItsGlyphsAndColoursComeWithTheFirstEmoji() throws {
        let gpu = try #require(TerminalGPU.shared)
        let font = UIFont.monospacedSystemFont(ofSize: 13, weight: .regular)
        let atlas = try #require(GlyphAtlas(font: font, scale: 3, device: gpu.device))
        let key = { (text: String, cells: Int) in
            GlyphAtlas.Key(text: text, bold: false, italic: false, cells: cells)
        }
        let first = atlas.entry(key("A", 1))
        let placed = try Self.texels(first.texels, of: atlas.mask.texture)
        let side = atlas.mask.texture.width
        for scalar in (0x4E00..<0x4E00 + 400).compactMap(UnicodeScalar.init) {
            _ = atlas.entry(key(String(scalar), 2))
        }
        #expect(atlas.mask.texture.width > side, "400 glyphs didn't grow the mask")
        #expect(atlas.generation == 0, "the atlas started over instead of growing")
        #expect(try Self.texels(first.texels, of: atlas.mask.texture) == placed)
        #expect(atlas.colors == nil, "text made a colour atlas")
        let emoji = atlas.entry(key("\u{1F600}", 2))
        #expect(emoji.colored && atlas.colors != nil)
    }

    private static func texels(_ rect: CGRect, of texture: any MTLTexture) throws -> [UInt8] {
        let (width, height) = (Int(rect.width), Int(rect.height))
        try #require(width > 0 && height > 0)
        var bytes = [UInt8](repeating: 0, count: width * height)
        texture.getBytes(
            &bytes,
            bytesPerRow: width,
            from: MTLRegionMake2D(Int(rect.minX), Int(rect.minY), width, height),
            mipmapLevel: 0
        )
        return bytes
    }

    /// `frame` drawn in the cells of `atlas`, with no cursor, on a texture `cols` by `rows` of
    /// them.
    static func drawn(
        _ frame: TerminalFrame,
        cols: Int,
        rows: Int,
        with atlas: GlyphAtlas,
        on gpu: TerminalGPU
    ) throws -> any MTLTexture {
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: TerminalGPU.format,
            width: cols * atlas.metrics.widthPx,
            height: rows * atlas.metrics.heightPx,
            mipmapped: false
        )
        descriptor.usage = [.renderTarget, .shaderRead]
        descriptor.storageMode = .shared
        let target = try #require(gpu.device.makeTexture(descriptor: descriptor))
        let buffer = try #require(gpu.queue.makeCommandBuffer())
        FrameRenderer(atlas: atlas, gpu: gpu).encode(
            frame,
            as: FrameLook(
                standing: TerminalGround(settled: frame),
                selection: SelectionLook(ground: .zero, text: nil),
                cursor: .off
            ),
            into: target,
            on: buffer
        )
        buffer.commit()
        buffer.waitUntilCompleted()
        return target
    }

    /// A frame carrying every row, packed as the core packs one: each row one run of text in the
    /// default colours, white on black, or on the colour `painted` gives it.
    static func packed(
        cols: Int,
        rows: [String],
        painted: [RGB?] = [],
        flags: TerminalFrame.Flags = []
    ) -> Data {
        var out: [UInt8] = []
        func u16(_ value: Int) { out += [UInt8(value & 0xff), UInt8(value >> 8)] }
        u16(Int(TerminalFrame.version))
        out += [UInt8](repeating: 1, count: 32)
        u16(4)
        out += Array("term".utf8)
        out += [UInt8](repeating: 0, count: 8)
        u16(cols)
        u16(rows.count)
        out.append(flags.rawValue)
        out += [255, 255, 255, 0, 0, 0, 0, 0, 0, 0]
        u16(0)
        u16(rows.count)
        for (index, text) in rows.enumerated() {
            u16(index)
            out.append(0)
            u16(1)
            u16(0)
            u16(text.count)
            let paint = painted.indices.contains(index) ? painted[index] : nil
            out += [0, 0, 0, 0]
            out += paint.map { [1, $0.red, $0.green, $0.blue] } ?? [0, 0, 0, 0]
            out += [0, 0, 0, 0, 0]
            u16(0)
            for character in text {
                let bytes = Array(String(character).utf8)
                out.append(UInt8(bytes.count))
                out += bytes
            }
        }
        return Data(out)
    }
}
