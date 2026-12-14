import Foundation

/// What a person sets in Settings, kept on this phone, by the names the screens read them with.
enum Preferences {
    /// The terminal's font size, in points before Dynamic Type scales it.
    static let fontSize = "terminalFontSize"
    static let defaultFontSize = 13.0
    static let fontSizes = 9.0...24.0
    /// Whether each key of the key bar is felt.
    static let haptics = "keyHaptics"
    /// The key bar's middle keys a person keeps, in their order (`KeyBarKeys`).
    static let keys = "keyBarKeys"
}
