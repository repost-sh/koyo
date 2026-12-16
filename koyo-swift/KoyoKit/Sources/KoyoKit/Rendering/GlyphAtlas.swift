import CoreGraphics
import CoreText
import KoyoPhoneCore
import KoyoWire
import Metal
import UIKit

/// The glyphs of one font, size and display scale, rasterised once each into textures the GPU
/// reads: a mask atlas, tinted with each cell's colour, and a colour atlas for colour emoji, made
/// the first time one is drawn. Every terminal drawn in that font shares it. A cell's text is
/// laid out alone by Core Text, a grapheme cluster as one, a wide character or an emoji across
/// its two cells; a character the core draws as a sprite (box drawing, blocks, Powerline,
/// `koyo_phone_sprite`) is filled from the shapes the core gives for the cell, as the Mac fills
/// them. Each atlas starts small and grows as it fills (`AtlasSheet`); each keeps smaller levels,
/// made when a terminal is drawn small, each glyph on a boundary of four texels with four
/// between, so it reads them without one glyph bleeding into the next.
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
    private static var made: [Made] = []

    /// An atlas alive, and the font size and scale it's of.
    private struct Made {
        let size: CGFloat
        let scale: CGFloat
        let atlas: GlyphAtlas
    }

    /// The atlas of the terminal's font, `pointSize` points at `scale` device pixels a point.
    /// Kept in LRU order so swiping across terminals at differing font sizes never thrashes
    /// CoreText rasterization.
    static func of(pointSize: CGFloat, scale: CGFloat, device: any MTLDevice) -> GlyphAtlas? {
        if let index = made.firstIndex(where: { $0.size == pointSize && $0.scale == scale }) {
            let entry = made.remove(at: index)
            made.append(entry)
            return entry.atlas
        }
        let font = UIFont.monospacedSystemFont(ofSize: pointSize, weight: .regular)
        guard let atlas = GlyphAtlas(font: font, scale: scale, device: device) else { return nil }
        made.append(Made(size: pointSize, scale: scale, atlas: atlas))
        if made.count > 16 { made.removeFirst() }
        return atlas
    }
    /// The mask atlas, tinted with each cell's colour.
    private(set) var mask: AtlasSheet
    /// The colour atlas, nil until a colour glyph is drawn.
    private(set) var colors: AtlasSheet?
    /// Bumped each time the atlases start over, so whoever placed glyphs places them again.
    private(set) var generation = 0
    private var entries: [Key: Entry] = [:]
    private var underlines: [TerminalFrame.Underline: Entry] = [:]
    private let fonts: [CTFont]
    private let device: any MTLDevice

    init?(font: UIFont, scale: CGFloat, device: any MTLDevice) {
        guard let mask = AtlasSheet(.mask, device: device) else { return nil }
        self.mask = mask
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

    /// Makes the smaller levels of each atlas glyphs were added to since, before a frame drawn at
    /// `scale` of the grid's pixels reads them: only a frame drawn smaller reads them.
    func prepare(_ buffer: any MTLCommandBuffer, scale: CGFloat) {
        let sheets = [mask, colors].compactMap(\.self).filter { $0.needsLevels(at: scale) }
        guard !sheets.isEmpty, let blit = buffer.makeBlitCommandEncoder() else { return }
        for sheet in sheets { sheet.makeLevels(blit) }
        blit.endEncoding()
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
        guard let sheet = colored ? colors ?? madeColors() : mask else { return Entry.none }
        guard let texels = sheet.place(bitmap) else {
            startOver()
            return place(bitmap, colored: colored, offset: offset)
        }
        return Entry(texels: texels, offset: offset, colored: colored)
    }

    /// The colour atlas, made now, the first colour glyph drawn: nil when the GPU makes none.
    private func madeColors() -> AtlasSheet? {
        colors = AtlasSheet(.colors, device: device)
        return colors
    }

    /// Empties both atlases, as when one is full at its largest: every glyph is rasterised again
    /// when next asked, the colour atlas made again with the first colour glyph.
    private func startOver() {
        entries = [:]
        underlines = [:]
        if let mask = AtlasSheet(.mask, device: device) { self.mask = mask }
        colors = nil
        generation += 1
    }
}

extension GlyphAtlas.Entry {
    static let none = GlyphAtlas.Entry(texels: .zero, offset: .zero, colored: false)
}
