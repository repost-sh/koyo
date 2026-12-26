import Foundation

/// A Mac's colour theme as the core hands it on (`koyo_phone::Themed`), in each appearance: what
/// its terminals are drawn in, and the interface's colours drawn from them as the Mac draws its
/// own (`koyo_themes::Ui`). The core draws the Mac's terminals in it itself; the screens take the
/// pair for the phone's appearance.
package struct MacTheme: Decodable, Hashable, Sendable {
    package let dark: ThemeScheme
    package let light: ThemeScheme

    /// The pair for the dark appearance when `dark`, else the light.
    package func scheme(dark: Bool) -> ThemeScheme {
        dark ? self.dark : light
    }
}

/// A theme in one appearance: its terminal colours and the interface's.
package struct ThemeScheme: Decodable, Hashable, Sendable {
    package let colors: ThemeColors
    package let ui: ThemeUI
}

/// A theme's terminal colours: its ground and text, cursor, selection, accent and the sixteen
/// colours a program names by number.
package struct ThemeColors: Decodable, Hashable, Sendable {
    package let background: RGB
    package let foreground: RGB
    package let cursor: RGB
    package let cursorText: RGB
    package let selectionBackground: RGB
    package let selectionForeground: RGB
    package let accent: RGB
    package let palette: [RGB]

    private enum CodingKeys: String, CodingKey {
        case background, foreground, cursor, accent, palette
        case cursorText = "cursor_text"
        case selectionBackground = "selection_background"
        case selectionForeground = "selection_foreground"
    }
}

/// The interface's colours under a theme, as the Mac draws its own.
package struct ThemeUI: Decodable, Hashable, Sendable {
    package let canvas: RGB
    package let rail: RGB
    package let card: RGB
    package let text: RGB
    package let onText: RGB
    package let muted: Shade
    package let hover: Shade
    package let selected: Shade
    package let hairline: Shade
    package let focusLine: Shade
    package let wash: Shade
    package let faintWash: Shade
    package let washLine: Shade
    package let accent: RGB
    package let onAccent: RGB
    package let bubble: RGB
    package let answer: RGB
    package let bubbleMuted: Shade
    package let danger: RGB
    package let added: RGB
    package let removed: RGB
    package let modified: RGB
    package let working: RGB
    package let workingFaded: RGB
    package let waiting: RGB
    package let code: ThemeCode

    private enum CodingKeys: String, CodingKey {
        case canvas, rail, card, text, muted, hover, selected, hairline, wash, accent, danger
        case added, removed, modified, working, waiting, code, bubble, answer
        case onText = "on_text"
        case focusLine = "focus_line"
        case faintWash = "faint_wash"
        case washLine = "wash_line"
        case onAccent = "on_accent"
        case workingFaded = "working_faded"
        case bubbleMuted = "bubble_muted"
    }
}

/// The colours of code by kind of token, from the theme's ANSI colours.
package struct ThemeCode: Decodable, Hashable, Sendable {
    package let comment: RGB
    package let keyword: RGB
    package let string: RGB
    package let number: RGB
    package let function: RGB
    package let kind: RGB
    package let tag: RGB
    package let attribute: RGB
}

/// A colour, and how much of what's under it it covers, from 0 to 1.
package struct Shade: Decodable, Hashable, Sendable {
    package let rgb: RGB
    package let alpha: Double
}

/// A colour as the core says one: `[r, g, b]`.
extension RGB: Decodable {
    package init(from decoder: any Decoder) throws {
        var channels = try decoder.unkeyedContainer()
        self.init(
            red: try channels.decode(UInt8.self),
            green: try channels.decode(UInt8.self),
            blue: try channels.decode(UInt8.self)
        )
    }
}
