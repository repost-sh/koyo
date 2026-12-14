import CoreGraphics
import CoreText
import KoyoPhoneCore
import Metal
import UIKit

/// The glyphs of one font, size and display scale, rasterised once each into textures the GPU
/// reads: a mask atlas, tinted with each cell's colour, and a colour atlas for colour emoji.
/// Every terminal drawn in that font shares it. A cell's text is laid out alone by Core Text, a
/// grapheme cluster as one, a wide character or an emoji across its two cells; a character the
/// core draws as a sprite (box drawing, blocks, Powerline, `koyo_phone_sprite`) is filled from
/// the shapes the core gives for the cell, as the Mac fills them. Both atlases keep smaller
/// levels, each glyph on a boundary of four texels with four between, so a terminal drawn small
/// reads them without one glyph bleeding into the next.
@MainActor
final class GlyphAtlas {
    /// Where a glyph is: its texels in its atlas, and where they sit from the cell's top left in
    /// device pixels. A glyph with nothing to draw has no texels.
    struct Entry {
        let texels: CGRect
        let offset: CGPoint
        let colored: Bool
    }

    struct Key: Hashable {
        let text: String
        let bold: Bool
        let italic: Bool
        let cells: Int
    }

    let metrics: CellMetrics
    let scale: CGFloat
    let pointSize: CGFloat

    /// The atlases alive, by font size and scale: every view of the same size and scale draws
    /// from one. The oldest goes when a fifth is made.
    private static var made: [(size: CGFloat, scale: CGFloat, atlas: GlyphAtlas)] = []

    /// The atlas of the terminal's font, `pointSize` points at `scale` device pixels a point.
    static func of(pointSize: CGFloat, scale: CGFloat, device: any MTLDevice) -> GlyphAtlas? {
        if let found = made.first(where: { $0.size == pointSize && $0.scale == scale }) {
            return found.atlas
        }
        let font = UIFont.monospacedSystemFont(ofSize: pointSize, weight: .regular)
        guard let atlas = GlyphAtlas(font: font, scale: scale, device: device) else { return nil }
        made.append((pointSize, scale, atlas))
        if made.count > 4 { made.removeFirst() }
        return atlas
    }
    private(set) var mask: any MTLTexture
    private(set) var colors: any MTLTexture
    /// Bumped each time the atlases start over, so whoever placed glyphs places them again.
    private(set) var generation = 0
    /// Whether glyphs were added since the smaller levels were last made.
    private var stale = false
    private var entries: [Key: Entry] = [:]
    private var underlines: [TerminalFrame.Underline: Entry] = [:]
    private var shelves = [Shelves(), Shelves()]
    private let fonts: [CTFont]
    private let device: any MTLDevice

    private static let side = 2048
    private static let levels = 4
    private static let gutter = 4

    init?(font: UIFont, scale: CGFloat, device: any MTLDevice) {
        guard let mask = Self.texture(.r8Unorm, device),
            let colors = Self.texture(.bgra8Unorm, device)
        else { return nil }
        self.mask = mask
        self.colors = colors
        self.device = device
        self.scale = scale
        pointSize = font.pointSize
        metrics = CellMetrics(font: font, scale: scale)
        let base = font as CTFont
        fonts = (0..<4).map { index in
            var traits: CTFontSymbolicTraits = []
            if index & 1 != 0 { traits.insert(.traitBold) }
            if index & 2 != 0 { traits.insert(.traitItalic) }
            return traits.isEmpty
                ? base : CTFontCreateCopyWithSymbolicTraits(base, 0, nil, traits, traits) ?? base
        }
    }

    private static func texture(
        _ format: MTLPixelFormat,
        _ device: any MTLDevice
    ) -> (any MTLTexture)? {
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: format,
            width: side,
            height: side,
            mipmapped: true
        )
        descriptor.mipmapLevelCount = levels
        descriptor.usage = [.shaderRead]
        descriptor.storageMode = .shared
        return device.makeTexture(descriptor: descriptor)
    }

    /// The glyph of `key`, rasterised the first time it's asked for.
    func entry(_ key: Key) -> Entry {
        if let entry = entries[key] { return entry }
        let entry = sprite(key) ?? text(key)
        entries[key] = entry
        return entry
    }

    /// One cell of a curly, dotted or dashed underline, as a mask: a wave of a period a cell, a
    /// dot every two strokes, or a dash with a gap either side, so cells side by side make one
    /// line.
    func underline(_ style: TerminalFrame.Underline) -> Entry {
        if let entry = underlines[style] { return entry }
        let stroke = max(1, (metrics.stroke * scale).rounded())
        let under = (metrics.underline * scale).rounded()
        let width = CGFloat(metrics.widthPx)
        let height = stroke * 6
        let middle = height / 2
        let pixels = Bitmap.gray(width: metrics.widthPx, height: Int(height)) { context in
            context.translateBy(x: 0, y: height)
            context.scaleBy(x: 1, y: -1)
            switch style {
            case .curly:
                let wave = CGMutablePath()
                wave.move(to: CGPoint(x: 0, y: middle))
                wave.addCurve(
                    to: CGPoint(x: width, y: middle),
                    control1: CGPoint(x: width / 2, y: middle - stroke * 3),
                    control2: CGPoint(x: width / 2, y: middle + stroke * 3)
                )
                context.addPath(wave)
                context.setStrokeColor(gray: 1, alpha: 1)
                context.setLineWidth(stroke)
                context.strokePath()
            case .dotted:
                var x: CGFloat = 0
                while x < width {
                    context.fill(
                        CGRect(x: x, y: middle - stroke / 2, width: stroke, height: stroke)
                    )
                    x += stroke * 2
                }
            case .dashed:
                let dash = (width * 2 / 3).rounded()
                context.fill(
                    CGRect(
                        x: ((width - dash) / 2).rounded(),
                        y: middle - stroke / 2,
                        width: dash,
                        height: stroke
                    )
                )
            case .none, .single, .double:
                break
            }
        }
        let entry = place(
            pixels,
            colored: false,
            offset: CGPoint(x: 0, y: under + stroke / 2 - middle)
        )
        underlines[style] = entry
        return entry
    }

    /// Makes the smaller levels of what was added since, before a frame reads them.
    func prepare(_ buffer: any MTLCommandBuffer) {
        guard stale, let blit = buffer.makeBlitCommandEncoder() else { return }
        blit.generateMipmaps(for: mask)
        blit.generateMipmaps(for: colors)
        blit.endEncoding()
        stale = false
    }

    private func sprite(_ key: Key) -> Entry? {
        guard key.text.unicodeScalars.count == 1,
            let scalar = key.text.unicodeScalars.first
        else { return nil }
        let width = UInt32(metrics.widthPx * key.cells)
        let height = UInt32(metrics.heightPx)
        let thickness = UInt32(metrics.thicknessPx)
        let needed = koyo_phone_sprite(scalar.value, width, height, thickness, nil, 0)
        guard needed > 0 else { return nil }
        var bytes = [UInt8](repeating: 0, count: needed)
        _ = bytes.withUnsafeMutableBufferPointer {
            koyo_phone_sprite(scalar.value, width, height, thickness, $0.baseAddress, needed)
        }
        let padX = Int(width) / 4 + 1
        let padY = Int(height) / 4 + 1
        let box = (width: Int(width) + 2 * padX, height: Int(height) + 2 * padY)
        let pixels = Bitmap.gray(width: box.width, height: box.height) { context in
            context.translateBy(x: 0, y: CGFloat(box.height))
            context.scaleBy(x: 1, y: -1)
            context.translateBy(x: CGFloat(padX), y: CGFloat(padY))
            try? SpriteShapes(bytes).fill(in: context)
        }
        return place(pixels, colored: false, offset: CGPoint(x: -padX, y: -padY))
    }

    private func text(_ key: Key) -> Entry {
        let font = fonts[(key.bold ? 1 : 0) | (key.italic ? 2 : 0)]
        let attributed = NSAttributedString(
            string: key.text,
            attributes: [
                NSAttributedString.Key(kCTFontAttributeName as String): font,
                NSAttributedString.Key(kCTForegroundColorFromContextAttributeName as String): true,
            ]
        )
        let line = CTLineCreateWithAttributedString(attributed)
        let bounds = CTLineGetBoundsWithOptions(line, .useGlyphPathBounds)
        guard !bounds.isNull, bounds.width > 0, bounds.height > 0 else { return Entry.none }
        let colored = Self.colored(line)
        let room = CGFloat(key.cells) * metrics.width
        let shrink = colored && bounds.width > room ? room / bounds.width : 1
        let pen = colored && shrink < 1 ? -bounds.minX * shrink : 0
        let pixels = scale * shrink
        let left = Int(((bounds.minX * shrink + pen) * scale).rounded(.down)) - 1
        let right = Int(((bounds.maxX * shrink + pen) * scale).rounded(.up)) + 1
        let bottom = Int((bounds.minY * pixels).rounded(.down)) - 1
        let top = Int((bounds.maxY * pixels).rounded(.up)) + 1
        let size = (width: right - left, height: top - bottom)
        let draw = { (context: CGContext) in
            context.translateBy(x: CGFloat(-left) + pen * self.scale, y: CGFloat(-bottom))
            context.scaleBy(x: pixels, y: pixels)
            context.textPosition = .zero
            CTLineDraw(line, context)
        }
        let image =
            colored
            ? Bitmap.color(width: size.width, height: size.height, draw: draw)
            : Bitmap.gray(width: size.width, height: size.height, draw: draw)
        let baseline = Int((metrics.ascent * scale).rounded())
        return place(image, colored: colored, offset: CGPoint(x: left, y: baseline - top))
    }

    /// Whether any of `line`'s runs is drawn in a font of colour glyphs, as an emoji is.
    private static func colored(_ line: CTLine) -> Bool {
        let runs = CTLineGetGlyphRuns(line) as? [CTRun] ?? []
        return runs.contains { run in
            let attributes = CTRunGetAttributes(run) as NSDictionary
            guard let value = attributes[kCTFontAttributeName],
                CFGetTypeID(value as CFTypeRef) == CTFontGetTypeID()
            else { return false }
            let font = unsafeDowncast(value as AnyObject, to: CTFont.self)
            return CTFontGetSymbolicTraits(font).contains(.traitColorGlyphs)
        }
    }

    private func place(_ bitmap: Bitmap, colored: Bool, offset: CGPoint) -> Entry {
        let atlas = colored ? 1 : 0
        guard
            let origin = shelves[atlas].reserve(
                bitmap.width,
                bitmap.height,
                side: Self.side,
                gutter: Self.gutter
            )
        else {
            startOver()
            return place(bitmap, colored: colored, offset: offset)
        }
        let texture = colored ? colors : mask
        let region = MTLRegionMake2D(origin.x, origin.y, bitmap.width, bitmap.height)
        bitmap.bytes.withUnsafeBytes { raw in
            if let base = raw.baseAddress {
                texture.replace(
                    region: region,
                    mipmapLevel: 0,
                    withBytes: base,
                    bytesPerRow: bitmap.bytesPerRow
                )
            }
        }
        stale = true
        let texels = CGRect(x: origin.x, y: origin.y, width: bitmap.width, height: bitmap.height)
        return Entry(texels: texels, offset: offset, colored: colored)
    }

    /// Empties both atlases, as when one is full: every glyph is rasterised again when next asked.
    private func startOver() {
        entries = [:]
        underlines = [:]
        shelves = [Shelves(), Shelves()]
        if let mask = Self.texture(.r8Unorm, device), let colors = Self.texture(.bgra8Unorm, device)
        {
            self.mask = mask
            self.colors = colors
        }
        generation += 1
    }
}

extension GlyphAtlas.Entry {
    static let none = GlyphAtlas.Entry(texels: .zero, offset: .zero, colored: false)
}

/// Rows of glyphs packed left to right, a new row under the last when one is full.
private struct Shelves {
    private var x = 0
    private var y = 0
    private var height = 0

    mutating func reserve(_ width: Int, _ height: Int, side: Int, gutter: Int) -> (x: Int, y: Int)?
    {
        let round = { (value: Int) in (value + gutter - 1) / gutter * gutter }
        let (w, h) = (round(width + gutter), round(height + gutter))
        if x + w > side {
            x = 0
            y += self.height
            self.height = 0
        }
        guard y + h <= side, w <= side else { return nil }
        defer {
            x += w
            self.height = max(self.height, h)
        }
        return (x, y)
    }
}

/// Pixels a glyph was drawn into, top row first.
struct Bitmap {
    let width: Int
    let height: Int
    let bytesPerRow: Int
    let bytes: [UInt8]

    /// Coverage, one byte a pixel: what `draw` fills in white on black.
    static func gray(width: Int, height: Int, draw: (CGContext) -> Void) -> Bitmap {
        render(
            width: width,
            height: height,
            channels: 1,
            space: CGColorSpaceCreateDeviceGray(),
            info: CGImageAlphaInfo.none.rawValue
        ) { context in
            context.setFillColor(gray: 1, alpha: 1)
            draw(context)
        }
    }

    /// Premultiplied colour, BGRA, as Metal's `bgra8Unorm` reads it.
    static func color(width: Int, height: Int, draw: (CGContext) -> Void) -> Bitmap {
        let info =
            CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
        return render(
            width: width,
            height: height,
            channels: 4,
            space: CGColorSpaceCreateDeviceRGB(),
            info: info,
            draw: draw
        )
    }

    private static func render(
        width: Int,
        height: Int,
        channels: Int,
        space: CGColorSpace,
        info: UInt32,
        draw: (CGContext) -> Void
    ) -> Bitmap {
        let (w, h) = (max(1, width), max(1, height))
        var bytes = [UInt8](repeating: 0, count: w * h * channels)
        bytes.withUnsafeMutableBytes { raw in
            guard
                let context = CGContext(
                    data: raw.baseAddress,
                    width: w,
                    height: h,
                    bitsPerComponent: 8,
                    bytesPerRow: w * channels,
                    space: space,
                    bitmapInfo: info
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
        var bytes = ByteReader(bytes) { _, _ in CutShort() }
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
