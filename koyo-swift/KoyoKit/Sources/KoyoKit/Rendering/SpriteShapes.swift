import CoreGraphics
import KoyoWire

/// A sprite's shapes as the core packs them (`koyo_phone_sprite`): rectangles of whole pixels
/// and paths filled by the nonzero rule, each at an alpha of the colour.
struct SpriteShapes {
    private let bytes: [UInt8]

    init(_ bytes: [UInt8]) {
        self.bytes = bytes
    }

    /// Shapes cut short: what was read of them is filled.
    struct CutShort: Error {}

    /// Fills the shapes in white into `context`, whose coordinates are the cell's device pixels,
    /// y down.
    func fill(in context: CGContext) throws(CutShort) {
        try bytes.withUnsafeBufferPointer { buffer throws(CutShort) in
            try Self.fill(UnsafeRawBufferPointer(buffer), in: context)
        }
    }

    private static func fill(
        _ shapes: UnsafeRawBufferPointer,
        in context: CGContext
    ) throws(CutShort) {
        var bytes = ByteReader(shapes) { _, _ in CutShort() }
        func i16() throws(CutShort) -> CGFloat { CGFloat(Int16(bitPattern: try bytes.u16())) }
        func f32() throws(CutShort) -> CGFloat { CGFloat(Float(bitPattern: try bytes.u32())) }
        for _ in 0..<(try bytes.u16()) {
            let kind = try bytes.u8()
            let alpha = CGFloat(try bytes.u8()) / 255
            context.setFillColor(gray: 1, alpha: alpha)
            if kind == 0 {
                let (left, top, right, bottom) = (try i16(), try i16(), try i16(), try i16())
                context.fill(CGRect(x: left, y: top, width: right - left, height: bottom - top))
            } else {
                let path = CGMutablePath()
                for _ in 0..<(try bytes.u16()) {
                    var points: [CGPoint] = []
                    for _ in 0..<(try bytes.u16()) {
                        points.append(CGPoint(x: try f32(), y: try f32()))
                    }
                    path.addLines(between: points)
                    path.closeSubpath()
                }
                context.addPath(path)
                context.fillPath(using: .winding)
            }
        }
    }
}
