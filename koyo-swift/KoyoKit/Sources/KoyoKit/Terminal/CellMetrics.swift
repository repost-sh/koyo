import CoreGraphics
import CoreText
import KoyoPhoneCore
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

    /// How much a grid of `cols` is scaled to be drawn in a view `width` wide: when another
    /// device leads the size, its grid fills the view's width, larger or smaller; when this
    /// phone leads, the grid is its own and drawn as it is.
    func scale(cols: Int, leadsElsewhere: Bool, viewWidth: CGFloat) -> CGFloat {
        guard leadsElsewhere, cols > 0 else { return 1 }
        return viewWidth / (CGFloat(cols) * width)
    }
}
