import KoyoWire
import SwiftUI
import UIKit

/// The app's colors, dark first as its screens are drawn: a deep canvas, cards raised over it,
/// hairlines between their rows, and words bright or muted. Each has a light counterpart from
/// the system's grouped colors, so a phone in the light appearance still reads; the dark ones
/// are the screens' own.
enum Palette {
    /// What a screen is drawn on.
    static let canvas = Color(dark: 0x0A0D12, light: .systemGroupedBackground)
    /// What sits behind the deck's cards, lifted slightly from the dark canvas and dimmed in light.
    static let deckBackdrop = Color(dark: 0x181B21, light: .systemGray4)
    /// What a chat is drawn on: the canvas in the dark, and white in the light, as GitHub's
    /// markdown, which the chat sets its answers as, is drawn on.
    static let chat = Color(dark: 0x0A0D12, light: .systemBackground)
    /// The switcher's card of a terminal, in either appearance, as a terminal's screen is dark:
    /// what a miniature is drawn on.
    static let terminalCard = Color(uiColor: UIColor(rgb: 0x0D1016))
    /// The person's message in a chat.
    static let bubble = Color(dark: 0x2A2E36, light: .tertiarySystemFill)
    /// A card raised over the canvas, holding rows.
    static let card = Color(dark: 0x1E2023, light: .secondarySystemGroupedBackground)
    /// The line between a card's rows, and around what's raised.
    static let hairline = Color(dark: 0x3A3C40, light: .separator)
    /// The title of a card of the overview other than the tab's.
    static let caption = Color(dark: 0xD8D8D8, light: .secondaryLabel)
    /// Words that say less: a path beside a title, a worktree's name, "No sessions".
    static let muted = Color(dark: 0x8E9398, light: .secondaryLabel)
    /// A session's badge, and the light at its top, which goes by its middle.
    static let badge = Color(dark: 0x2B2D32, light: .tertiarySystemFill)
    static let badgeTop = Color(dark: 0x535559, light: .secondarySystemFill)
    /// The dark edge around a session's badge, and the light just inside it, brightest at the top.
    static let badgeEdge = Color(dark: 0x0F1012, light: .separator)
    static let badgeRimTop = Color(dark: 0x7A7C80, light: .separator)
    static let badgeRim = Color(dark: 0x45474C, light: .separator)
    static let badgeRimBottom = Color(dark: 0x3C4043, light: .separator)
    /// A row's chevron, quieter than the words beside it.
    static let chevron = Color(dark: 0x6C7075, light: .tertiaryLabel)
    /// A terminal's prompt on its badge.
    static let prompt = Color(dark: 0x7FE989, light: .systemGreen)
    /// A line a change added, and one it removed.
    static let added = Color(uiColor: .systemGreen)
    static let removed = Color(uiColor: .systemRed)
    /// The Mac's dot for what waits for the person, and its spinner: an agent at work, and what one
    /// left running in the background.
    static let waiting = Color(dark: 0x767FF9, light: UIColor(rgb: 0x4640E7))
    static let working = Color(dark: 0xFDAB21, light: UIColor(rgb: 0xE68505))
    static let workingFaded = Color(dark: 0x7E6844, light: UIColor(rgb: 0xD3BB9C))
    /// A chat whose turn failed.
    static let failed = Color(uiColor: .systemRed)
}

extension Color {
    /// `dark`, an RGB written as hex, in the dark appearance, and `light` in the light one.
    init(dark: UInt32, light: UIColor) {
        self.init(uiColor: UIColor(dark: dark, light: light))
    }
}

extension UIColor {
    /// `rgb`, written as hex, in either appearance.
    convenience init(rgb: UInt32) {
        self.init(
            red: CGFloat((rgb >> 16) & 0xFF) / 255,
            green: CGFloat((rgb >> 8) & 0xFF) / 255,
            blue: CGFloat(rgb & 0xFF) / 255,
            alpha: 1
        )
    }

    /// `dark`, an RGB written as hex, in the dark appearance, and `light` in the light one.
    convenience init(dark: UInt32, light: UIColor) {
        self.init(dark: UIColor(rgb: dark), light: light)
    }

    /// `dark` in the dark appearance, and `light` in the light one.
    convenience init(dark: UIColor, light: UIColor) {
        self.init { traits in traits.userInterfaceStyle == .dark ? dark : light }
    }
}
