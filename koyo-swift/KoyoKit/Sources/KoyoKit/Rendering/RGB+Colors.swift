import KoyoPhoneCore
import KoyoWire
import Metal
import SwiftUI

/// A colour of the packed frame as the screens draw it: in SwiftUI, Core Graphics and Metal, and
/// the terminal's own ground before its screen says one.
extension RGB {
    /// The ground a terminal is drawn on until its screen says its own: the dark pair's
    /// background the core gives every terminal's engine as it attaches it (`koyo_phone_colors`),
    /// so a page or a card with no screen yet stands on what its screen will.
    static let terminalGround: RGB = {
        let ground = koyo_phone_colors().dark.background
        return RGB(red: ground.0, green: ground.1, blue: ground.2)
    }()

    var color: Color {
        Color(red: Double(red) / 255, green: Double(green) / 255, blue: Double(blue) / 255)
    }

    var cgColor: CGColor {
        CGColor(
            srgbRed: CGFloat(red) / 255,
            green: CGFloat(green) / 255,
            blue: CGFloat(blue) / 255,
            alpha: 1
        )
    }

    /// The colour a drawable is cleared to.
    var clear: MTLClearColor {
        MTLClearColor(
            red: Double(red) / 255,
            green: Double(green) / 255,
            blue: Double(blue) / 255,
            alpha: 1
        )
    }

    /// The colour as an instance carries it, at `alpha`.
    func rgba(_ alpha: UInt8) -> SIMD4<UInt8> {
        SIMD4(red, green, blue, alpha)
    }

    /// Whether it's dark enough that light words read on it.
    var isDark: Bool {
        (0.299 * Double(red) + 0.587 * Double(green) + 0.114 * Double(blue)) / 255 < 0.5
    }
}
