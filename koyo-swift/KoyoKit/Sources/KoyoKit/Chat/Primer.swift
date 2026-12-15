import SwiftUI
import UIKit

/// GitHub's markdown as Primer draws it (`github-markdown.css`), the look a chat's markdown takes:
/// its colours in the light appearance and the dark, and its sizes, each a share of the text's
/// size, `em`, as the stylesheet gives them.
enum Primer {
    /// Words.
    static let text = color(light: 0x1F2328, dark: 0xF0F6FC)
    /// Words that say less: a quote, the smallest heading, a list's marks.
    static let muted = color(light: 0x59636E, dark: 0x9198A1)
    /// A link.
    static let accent = color(light: 0x0969DA, dark: 0x4493F8)
    /// What a table's odd rows are drawn on.
    static let ground = color(light: 0xFFFFFF, dark: 0x0D1117)
    /// A block of code, and a table's even rows.
    static let wash = color(light: 0xF6F8FA, dark: 0x151B23)
    /// Code inline.
    static let codeWash = color(light: 0x818B98, dark: 0x656C76, alpha: (0x1F, 0x33))
    /// A quote's bar, a rule, and the lines around a table's cells.
    static let line = color(light: 0xD1D9E0, dark: 0x3D444D)
    /// The line under the two largest headings.
    static let faintLine = color(light: 0xD1D9E0, dark: 0x3D444D, alpha: (0xB3, 0xB3))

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

    /// `light` in the light appearance and `dark` in the dark, written as hex, each `alpha` of
    /// the way opaque out of 255.
    private static func color(
        light: UInt32,
        dark: UInt32,
        alpha: (light: UInt32, dark: UInt32) = (0xFF, 0xFF)
    ) -> Color {
        Color(
            uiColor: UIColor(
                dark: UIColor(rgb: dark).withAlphaComponent(CGFloat(alpha.dark) / 255),
                light: UIColor(rgb: light).withAlphaComponent(CGFloat(alpha.light) / 255)
            )
        )
    }
}
