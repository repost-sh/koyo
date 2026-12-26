import KoyoWire
import SwiftUI
import UIKit

/// The app's colours: the Mac's colour theme's for the appearance the phone shows
/// (`ThemeScheme`), drawn from it as the Mac draws its own window (`koyo_themes::Ui`), so the
/// phone's screens and its terminals stand in the theme picked on the Mac. Every screen finds it in
/// its environment (`\.palette`); before the core gives a theme, it's the system's colours.
struct Palette: Hashable {
    /// What a screen is drawn on.
    let canvas: Color
    /// What the home's list of spaces stands on, as the Mac's sidebar stands on its rail.
    let rail: Color
    /// What a chat is drawn on.
    let chat: Color
    /// The card code is shown on: the theme's terminal ground.
    let terminalCard: Color
    /// What the person's message in a chat stands on, the accent toned down until words read on it;
    /// what's in it is drawn in `inBubble`.
    let bubble: Color
    /// What an answer of the agent's stands on, a quiet shade off the chat.
    let answer: Color
    /// Words that say less in a `bubble`.
    let bubbleMuted: Color
    /// Code inline.
    let wash: Color
    /// A card raised over the canvas or the rail, holding rows.
    let card: Color
    /// The line between a card's rows, and around what's raised.
    let hairline: Color
    /// Words that say a lot, and those that say less: a path beside a title, "No sessions".
    let text: Color
    private(set) var muted: Color
    /// A session's badge, the light at its top, the dark edge around it and the light just
    /// inside that edge, brightest at the top.
    let badge: Color
    let badgeTop: Color
    let badgeEdge: Color
    let badgeRimTop: Color
    let badgeRim: Color
    let badgeRimBottom: Color
    /// A row's chevron, quieter than the words beside it.
    let chevron: Color
    /// A terminal's prompt on its badge.
    let prompt: Color
    /// A line a change added, and one it removed.
    let added: Color
    let removed: Color
    /// The Mac's dot for what waits for the person, and its spinner: an agent at work, and what one
    /// left running in the background.
    let waiting: Color
    let working: Color
    let workingFaded: Color
    /// A chat whose turn failed.
    let failed: Color
    /// Links, switches and what's chosen.
    private(set) var accent: Color
    /// Whether a link has a line under it, where its colour is the words' around it.
    private(set) var underlinesLinks = false
    /// What's drawn on a fill of the accent, the send button's arrow.
    let onAccent: Color
    /// A block of code, a table's even rows, and what a tool gave back.
    let codeWash: Color
    /// A quote's bar, a rule, and the lines around a table's cells and a block of code.
    let washLine: Color
}

extension Palette {
    /// The colours of `scheme`, a theme in one appearance.
    init(_ scheme: ThemeScheme) {
        let ui = scheme.ui
        let toward = { (amount: Double) in ui.card.mixed(with: ui.text, amount).color }
        self.init(
            canvas: ui.canvas.color,
            rail: ui.rail.color,
            chat: ui.canvas.color,
            terminalCard: scheme.colors.background.color,
            bubble: ui.bubble.color,
            answer: ui.answer.color,
            bubbleMuted: ui.bubbleMuted.color,
            wash: ui.wash.color,
            card: ui.card.color,
            hairline: ui.hairline.color,
            text: ui.text.color,
            muted: ui.muted.color,
            badge: toward(0.06),
            badgeTop: toward(0.22),
            badgeEdge: ui.rail.color,
            badgeRimTop: toward(0.36),
            badgeRim: toward(0.16),
            badgeRimBottom: toward(0.11),
            chevron: ui.text.color.opacity(0.4),
            prompt: ui.added.color,
            added: ui.added.color,
            removed: ui.removed.color,
            waiting: ui.waiting.color,
            working: ui.working.color,
            workingFaded: ui.workingFaded.color,
            failed: ui.danger.color,
            accent: ui.accent.color,
            onAccent: ui.onAccent.color,
            codeWash: ui.faintWash.color,
            washLine: ui.washLine.color
        )
    }

    /// The colours of what stands in a `bubble`, where the accent would be lost on itself: links and
    /// what's chosen in the text's colour, a link told by the line under it, and quieter words less
    /// quiet than on the canvas.
    var inBubble: Palette {
        var inside = self
        inside.muted = bubbleMuted
        inside.accent = text
        inside.underlinesLinks = true
        return inside
    }

    /// The system's colours, which a screen stands in only before the core gives a theme.
    static let system = Palette(
        canvas: Color(uiColor: .systemGroupedBackground),
        rail: Color(uiColor: .systemGroupedBackground),
        chat: Color(uiColor: .systemBackground),
        terminalCard: Color(uiColor: .secondarySystemBackground),
        bubble: Color(uiColor: .tintColor).opacity(0.3),
        answer: Color(uiColor: .secondarySystemBackground),
        bubbleMuted: Color(uiColor: .label).opacity(0.75),
        wash: Color(uiColor: .tertiarySystemFill),
        card: Color(uiColor: .secondarySystemGroupedBackground),
        hairline: Color(uiColor: .separator),
        text: Color(uiColor: .label),
        muted: Color(uiColor: .secondaryLabel),
        badge: Color(uiColor: .tertiarySystemFill),
        badgeTop: Color(uiColor: .secondarySystemFill),
        badgeEdge: Color(uiColor: .separator),
        badgeRimTop: Color(uiColor: .separator),
        badgeRim: Color(uiColor: .separator),
        badgeRimBottom: Color(uiColor: .separator),
        chevron: Color(uiColor: .tertiaryLabel),
        prompt: Color(uiColor: .systemGreen),
        added: Color(uiColor: .systemGreen),
        removed: Color(uiColor: .systemRed),
        waiting: Color(uiColor: .systemIndigo),
        working: Color(uiColor: .systemOrange),
        workingFaded: Color(uiColor: .systemOrange).opacity(0.5),
        failed: Color(uiColor: .systemRed),
        accent: Color(uiColor: .tintColor),
        onAccent: .white,
        codeWash: Color(uiColor: .secondarySystemFill),
        washLine: Color(uiColor: .separator)
    )
}

extension EnvironmentValues {
    /// The colours the screens here are drawn in.
    @Entry var palette = Palette.system
}

extension RGB {
    /// `amount` of the way from this colour to `other`, channel by channel.
    func mixed(with other: RGB, _ amount: Double) -> RGB {
        let channel = { (from: UInt8, to: UInt8) in
            UInt8(
                (Double(from) + (Double(to) - Double(from)) * amount).rounded().clamped(to: 0...255)
            )
        }
        return RGB(
            red: channel(red, other.red),
            green: channel(green, other.green),
            blue: channel(blue, other.blue)
        )
    }
}

extension Shade {
    var color: Color { rgb.color.opacity(alpha) }
}
