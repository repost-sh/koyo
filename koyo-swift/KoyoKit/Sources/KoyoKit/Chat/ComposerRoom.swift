import CoreGraphics

/// The room a chat's composer takes at its page's bottom, which the pane strip floats over: how
/// tall it stands, and how far up the panel it rides on is. Each is said on its own, never with
/// what the page keeps clear there, the keyboard, which comes and goes at a moment of its own.
struct ComposerRoom: Hashable {
    var height: CGFloat = 0
    var panel: CGFloat = 0

    /// How far up from the page's bottom the composer's foot is on a page that keeps `bottom` clear.
    func foot(over bottom: CGFloat) -> CGFloat {
        max(bottom, panel)
    }

    /// How far up its top is: by its usual height before it's measured.
    func top(over bottom: CGFloat) -> CGFloat {
        foot(over: bottom) + (height > 0 ? height : Metrics.Chat.composerFallback)
    }
}
