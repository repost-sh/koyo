import KoyoWire
import Metal
import SwiftUI

/// A colour of the packed frame as the screens draw it: in SwiftUI, Core Graphics and Metal.
extension RGB {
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
