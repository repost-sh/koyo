import CoreGraphics
import Observation

/// The panel a chat's composer opens under itself, in the keyboard's place: whether it's open, and
/// how far up the screen it reaches as it's drawn, which the composer rides on and the chat over it
/// as it opens, goes along with a finger and closes. Taking the keyboard's place it keeps the
/// keyboard's room until it's up there, so the composer stays still.
@MainActor
@Observable
final class ComposerPanel {
    /// Whether the person has it open.
    var open = false {
        didSet {
            if !open { kept = 0 }
        }
    }
    /// What the person attaches from it now.
    var attaching: Attaching?
    /// How far up from the screen's bottom it's drawn now; 0 while it's away.
    private(set) var reach: CGFloat = 0
    /// The room of the keyboard it takes the place of, until it's as far up.
    private var kept: CGFloat = 0

    /// Opens it, in the place of a keyboard that takes `keyboard` of the screen's bottom; 0 for
    /// none.
    func show(over keyboard: CGFloat) {
        kept = keyboard
        open = true
    }

    func close() {
        if open { open = false }
    }

    /// It's drawn `reach` up from the screen's bottom now.
    func reaches(_ reach: CGFloat) {
        let reach = max(0, reach)
        guard reach != self.reach else { return }
        self.reach = reach
        if kept > 0, reach + Metrics.Panel.gap >= kept - 0.5 { kept = 0 }
    }

    /// The room the composer leaves under it for the panel: no more than `keyboard`, the panel's own
    /// place, so that pulled up from there it covers the composer.
    func room(within keyboard: CGFloat) -> CGFloat {
        let under = reach > 0 ? min(reach + Metrics.Panel.gap, keyboard) : 0
        return max(under, kept)
    }
}
