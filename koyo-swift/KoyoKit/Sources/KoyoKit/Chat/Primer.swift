import SwiftUI
import UIKit

/// GitHub's markdown as Primer draws it (`github-markdown.css`), the look a chat's markdown takes:
/// its sizes, each a share of the text's size, `em`, as the stylesheet gives them. Its colours are
/// the theme's (`Palette`).
enum Primer {
    /// A heading's size at `level`, as a share of the text's: `h1` to `h6`.
    static func size(ofHeading level: Int) -> CGFloat {
        switch level {
        case 1: 2
        case 2: 1.5
        case 3: 1.25
        case 4: 1
        case 5: 0.875
        default: 0.85
        }
    }

    /// How much smaller code is than the words around it.
    static let code: CGFloat = 0.85
    /// Code inline, as shares of the text's size: how far its box reaches past its words on each
    /// side, room its words leave it, and over and under them; how round its box is; and, in
    /// points, its hairline's width, which a block of code has round it too.
    static let codeRoom: CGFloat = 0.4
    static let codeLift: CGFloat = 0.2
    static let codeCorners: CGFloat = 0.3
    static let codeLine: CGFloat = 0.5
    /// The room between a line's words and the next line's, for the stylesheet's line height of
    /// 1.5 over the system font's own, about 1.2.
    static let leading: CGFloat = 0.3
    /// The room under a block, and over a heading or a rule.
    static let blockRoom: CGFloat = 16
    static let headingRoom: CGFloat = 24
    /// The room between two items of a list.
    static let itemRoom: CGFloat = 4
    /// Around a block of code, and in a table's cell.
    static let codePadding: CGFloat = 16
    static let cell = EdgeInsets(top: 6, leading: 13, bottom: 6, trailing: 13)
    /// How round a block of code is.
    static let corners: CGFloat = 6
}
