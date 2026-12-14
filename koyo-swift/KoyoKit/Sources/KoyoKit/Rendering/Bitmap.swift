import CoreGraphics

/// Pixels a glyph was drawn into, top row first.
struct Bitmap {
    let width: Int
    let height: Int
    let bytesPerRow: Int
    let bytes: [UInt8]

    /// Coverage, one byte a pixel: what `draw` fills in white on black.
    static func gray(width: Int, height: Int, draw: (CGContext) -> Void) -> Bitmap {
        render(width: width, height: height, format: .gray) { context in
            context.setFillColor(gray: 1, alpha: 1)
            draw(context)
        }
    }

    /// Premultiplied colour, BGRA, as Metal's `bgra8Unorm` reads it.
    static func color(width: Int, height: Int, draw: (CGContext) -> Void) -> Bitmap {
        render(width: width, height: height, format: .color, draw: draw)
    }

    /// How a bitmap's pixels are laid out: bytes a pixel, colour space and alpha.
    private struct Format {
        let channels: Int
        let space: CGColorSpace
        let info: UInt32

        static let gray = Format(
            channels: 1,
            space: CGColorSpaceCreateDeviceGray(),
            info: CGImageAlphaInfo.none.rawValue
        )
        static let color = Format(
            channels: 4,
            space: CGColorSpaceCreateDeviceRGB(),
            info: CGImageAlphaInfo.premultipliedFirst.rawValue
                | CGBitmapInfo.byteOrder32Little.rawValue
        )
    }

    private static func render(
        width: Int,
        height: Int,
        format: Format,
        draw: (CGContext) -> Void
    ) -> Bitmap {
        let (w, h) = (max(1, width), max(1, height))
        let channels = format.channels
        var bytes = [UInt8](repeating: 0, count: w * h * channels)
        bytes.withUnsafeMutableBytes { raw in
            guard
                let context = CGContext(
                    data: raw.baseAddress,
                    width: w,
                    height: h,
                    bitsPerComponent: 8,
                    bytesPerRow: w * channels,
                    space: format.space,
                    bitmapInfo: format.info
                )
            else { return }
            context.setShouldAntialias(true)
            context.setAllowsFontSmoothing(false)
            context.setShouldSubpixelPositionFonts(false)
            context.setShouldSubpixelQuantizeFonts(false)
            draw(context)
        }
        return Bitmap(width: w, height: h, bytesPerRow: w * channels, bytes: bytes)
    }
}
