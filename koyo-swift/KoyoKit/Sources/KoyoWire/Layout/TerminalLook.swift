import Foundation

/// How a Mac draws terminals in its theme, in each appearance (`koyo_app_api::Look`): the pair
/// for the phone's own appearance goes to an attached terminal (`TerminalAct.colors`).
package struct TerminalLook: Decodable, Hashable, Sendable {
    package let dark: TerminalColors
    package let light: TerminalColors
}

/// A terminal's text and ground where its program sets none, each 0xRRGGBB, the ground tinted as
/// the Mac's theme tints it.
package struct TerminalColors: Codable, Hashable, Sendable {
    package let foreground: UInt32
    package let background: UInt32

    package init(foreground: UInt32, background: UInt32) {
        self.foreground = foreground
        self.background = background
    }
}
