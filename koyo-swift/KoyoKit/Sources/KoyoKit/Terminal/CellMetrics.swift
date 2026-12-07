import CoreGraphics
import CoreText
import UIKit

/// A cell of the terminal's monospaced font, in points, and the arithmetic of grids: how many
/// cells a view holds, and how a grid another device leads is scaled to the view's width.
struct CellMetrics: Equatable {
    /// How far one cell advances.
    let width: CGFloat
    /// One line, from the ascent's top to the descent's bottom with the leading.
    let height: CGFloat
    /// From a line's top to its baseline.
    let ascent: CGFloat

    init(width: CGFloat, height: CGFloat, ascent: CGFloat) {
        self.width = width
        self.height = height
        self.ascent = ascent
    }

    /// The cell of `font`: the advance of its "M", and its line, each whole pixels of `scale`
    /// so cells meet without seams.
    init(font: UIFont, scale: CGFloat) {
        let ctFont = font as CTFont
        var glyph = CGGlyph()
        var character = UniChar(UInt8(ascii: "M"))
        CTFontGetGlyphsForCharacters(ctFont, &character, &glyph, 1)
        var advance = CGSize.zero
        CTFontGetAdvancesForGlyphs(ctFont, .horizontal, &glyph, &advance, 1)
        let pixel = { (points: CGFloat) in (points * scale).rounded(.up) / scale }
        width = pixel(advance.width)
        ascent = pixel(font.ascender)
        height = pixel(font.ascender - font.descender + font.leading)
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
