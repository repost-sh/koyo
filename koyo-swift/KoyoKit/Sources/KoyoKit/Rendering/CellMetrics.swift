import CoreGraphics
import CoreText
import KoyoPhoneCore
import KoyoWire
import UIKit

/// A cell of the terminal's monospaced font, as the Mac measures it (`koyo_phone_cell`): as wide
/// as the font's "M" advances, as tall as its ascent and descent with the room every device gives
/// between lines and no leading of the font's, the baseline in the middle of that room, each a
/// whole number of pixels. And the arithmetic of grids: how many cells a view holds, and how a
/// grid another device leads is scaled to the view's width.
struct CellMetrics: Equatable {
    /// How far one cell advances.
    let width: CGFloat
    /// One line, its ascent and descent with the room between lines.
    let height: CGFloat
    /// From a line's top to its baseline.
    let ascent: CGFloat
    /// From a line's top to its underline's top.
    let underline: CGFloat
    /// How thick an underline or a strike is.
    let stroke: CGFloat
    /// The cell in the device pixels it was measured at, and how thick a light box-drawing line
    /// is in them: what a sprite is drawn in.
    let widthPx: Int
    let heightPx: Int
    let thicknessPx: Int

    init(width: CGFloat, height: CGFloat, ascent: CGFloat) {
        self.width = width
        self.height = height
        self.ascent = ascent
        underline = ascent + 1
        stroke = 1
        widthPx = Int(width.rounded())
        heightPx = Int(height.rounded())
        thicknessPx = max(1, Int((width / 8).rounded()))
    }

    /// The cell under `point` of a grid `cols` by `rows` drawn in these cells from its top left:
    /// its column and row, the nearest of the grid's for a point past its edge.
    func cell(under point: CGPoint, cols: Int, rows: Int) -> (col: Int, row: Int) {
        (
            Int(point.x / width).clamped(to: 0...max(0, cols - 1)),
            Int(point.y / height).clamped(to: 0...max(0, rows - 1))
        )
    }

    /// The cell of `font` at `scale` device pixels a point.
    init(font: UIFont, scale: CGFloat) {
        let ctFont = font as CTFont
        var glyph = CGGlyph()
        var character = UniChar(UInt8(ascii: "M"))
        CTFontGetGlyphsForCharacters(ctFont, &character, &glyph, 1)
        var advance = CGSize.zero
        CTFontGetAdvancesForGlyphs(ctFont, .horizontal, &glyph, &advance, 1)
        let cell = koyo_phone_cell(
            Float(font.pointSize),
            Float(advance.width),
            Float(CTFontGetAscent(ctFont)),
            Float(CTFontGetDescent(ctFont)),
            Float(scale)
        )
        let whole = { (points: Float) in (CGFloat(points) * scale).rounded() / scale }
        width = CGFloat(cell.width_px) / scale
        height = CGFloat(cell.height_px) / scale
        ascent = whole(cell.baseline)
        underline = whole(cell.underline)
        stroke = whole(cell.stroke)
        widthPx = Int(cell.width_px)
        heightPx = Int(cell.height_px)
        thicknessPx = Int(cell.thickness_px)
    }

    /// The grid a view of `size` holds, at least one cell each way, with each cell's size in
    /// the pixels of `scale`, as the daemon wants it.
    func grid(fitting size: CGSize, scale: CGFloat) -> Grid {
        Grid(
            cols: max(1, Int((size.width / width).rounded(.down))),
            rows: max(1, Int((size.height / height).rounded(.down))),
            cellWidthPx: Int((width * scale).rounded()),
            cellHeightPx: Int((height * scale).rounded())
        )
    }

    /// The smallest font size a terminal is drawn in.
    static let smallest: CGFloat = 4

    /// The font size, in steps of a quarter point and at least `smallest`, whose cells fit `cols`
    /// columns in `width`, from the font `pointSize` points at `scale` device pixels a point: what
    /// a grid another device leads is drawn in, so its glyphs are rasterised for the size they show
    /// at.
    static func pointSize(
        fitting cols: Int,
        in width: CGFloat,
        from pointSize: CGFloat,
        scale: CGFloat
    )
        -> CGFloat
    {
        let cell = { (size: CGFloat) in
            CellMetrics(font: .monospacedSystemFont(ofSize: size, weight: .regular), scale: scale)
                .width
        }
        var size = (pointSize * width / (CGFloat(cols) * cell(pointSize)) * 4).rounded(.down) / 4
        while size > smallest, CGFloat(cols) * cell(size) > width {
            size -= 0.25
        }
        return max(smallest, size)
    }
}
