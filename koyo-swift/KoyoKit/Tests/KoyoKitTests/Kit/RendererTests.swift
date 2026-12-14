import Foundation
import Metal
import Testing

@testable import KoyoKit
@testable import KoyoWire

/// The renderer on the GPU: block elements fill their cells, so rows of them meet with no gap,
/// as Claude Code's avatar needs.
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
        let renderer = FrameRenderer(atlas: atlas, gpu: gpu)
        let size = renderer.extent(of: frame)
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: TerminalGPU.format,
            width: Int(size.width),
            height: Int(size.height),
            mipmapped: false
        )
        descriptor.usage = [.renderTarget, .shaderRead]
        descriptor.storageMode = .shared
        let target = try #require(gpu.device.makeTexture(descriptor: descriptor))
        let buffer = try #require(gpu.queue.makeCommandBuffer())
        renderer.encode(frame, into: target, on: buffer, scale: 1, selection: .zero)
        buffer.commit()
        buffer.waitUntilCompleted()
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

    /// A frame carrying every row, packed as the core packs one: each row one run of text in the
    /// default colours, white on black.
    static func packed(cols: Int, rows: [String]) -> Data {
        var out: [UInt8] = []
        func u16(_ value: Int) { out += [UInt8(value & 0xff), UInt8(value >> 8)] }
        u16(Int(TerminalFrame.version))
        out += [UInt8](repeating: 1, count: 32)
        u16(4)
        out += Array("term".utf8)
        out += [UInt8](repeating: 0, count: 8)
        u16(cols)
        u16(rows.count)
        out.append(0)
        out += [255, 255, 255, 0, 0, 0, 0, 0, 0, 0]
        u16(0)
        u16(rows.count)
        for (index, text) in rows.enumerated() {
            u16(index)
            out.append(0)
            u16(1)
            u16(0)
            u16(text.count)
            out += [UInt8](repeating: 0, count: 13)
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
