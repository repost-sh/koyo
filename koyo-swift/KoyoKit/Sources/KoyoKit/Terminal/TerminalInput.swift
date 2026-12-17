import KoyoPhone
import KoyoWire
import Observation
import UIKit

/// What's typed into a terminal's screen, from the soft keyboard, a hardware one and the key bar
/// alike: the modifiers the bar holds for the next key, and the pane that takes the keys, the one
/// last touched, with whether it has the soft keyboard up. Each key goes to that pane, held
/// modifiers making a chord of it, and lets them go.
@MainActor
@Observable
final class TerminalInput {
    /// The modifiers held for the next key.
    private(set) var held: HeldModifiers = []
    /// Whether the pane taking keys has the keyboard, as UIKit last said.
    private(set) var keyboard = false
    /// The pane taking keys: the one last touched, else the first shown.
    private(set) var focus: TerminalKey?
    /// Whether the keyboard is put away for the screen being zoomed out to the overview, where
    /// no pane takes it.
    private(set) var away = false
    /// Whether the keyboard was up when it was put away, so it comes back only then.
    @ObservationIgnored private var wasUp = false
    /// Whether each key the bar presses is felt.
    @ObservationIgnored var haptics = true
    @ObservationIgnored private var panes: [TerminalKey: Weak<TerminalView>] = [:]
    @ObservationIgnored private let feel = UIImpactFeedbackGenerator(style: .light)

    /// Whether any terminal pane controlled by this input currently owns the soft keyboard.
    var hasKeyboard: Bool {
        keyboard || pane?.isFirstResponder == true
    }

    /// The pane taking keys.
    private var pane: TerminalView? {
        focus.flatMap { panes[$0]?.value }
    }

    /// `pane` shows; an active pane or the first to show takes the keys.
    func shows(_ pane: TerminalView, active: Bool = true) {
        panes[pane.session.key] = Weak(pane)
        if active || focus == nil { focus = pane.session.key }
    }

    /// `pane` was touched: it takes the keys, and the keyboard.
    @discardableResult
    func focus(on pane: TerminalView) -> Bool {
        away = false
        panes[pane.session.key] = Weak(pane)
        focus = pane.session.key
        return pane.becomeFirstResponder()
    }

    /// Moves key focus to the sibling pane `key` as the user swipes to it, keeping the soft
    /// keyboard up without bouncing if it was already open in a terminal or chat pane.
    func activate(_ key: TerminalKey, keepKeyboard: Bool = false) {
        let hadKeyboard = keepKeyboard || hasKeyboard
        if focus != key { focus = key }
        if hadKeyboard, !away, let target = panes[key]?.value, !target.isFirstResponder {
            target.becomeFirstResponder()
        }
    }

    /// Dismisses the soft keyboard when moving to a non-terminal pane without locking `away`.
    func resignKeyboard() {
        pane?.resignFirstResponder()
    }

    /// Opens the soft keyboard for the focused terminal pane, falling back to any mounted pane.
    func showKeyboard() {
        away = false
        if let pane, pane.window != nil {
            pane.becomeFirstResponder()
            return
        }
        if let mounted = panes.values.compactMap(\.value).first(where: { $0.window != nil }) {
            focus = mounted.session.key
            mounted.becomeFirstResponder()
        }
    }

    /// Whether the pane of `key` takes the keyboard as it shows.
    func takesKeyboard(_ key: TerminalKey) -> Bool {
        !away && focus == key
    }

    /// The screen zooms out to the overview: the keyboard goes, and no pane takes it until the
    /// screen is back.
    func putAway() {
        guard !away else { return }
        away = true
        wasUp = pane?.isFirstResponder == true
        pane?.resignFirstResponder()
    }

    /// The screen is back from the overview: the pane taking keys takes the keyboard again if it
    /// had it.
    func bringBack() {
        away = false
        if wasUp { pane?.becomeFirstResponder() }
    }

    /// The soft keyboard put away, or brought back for the pane taking keys.
    func toggleKeyboard() {
        guard let pane else { return }
        if pane.isFirstResponder {
            pane.resignFirstResponder()
        } else {
            pane.becomeFirstResponder()
        }
    }

    /// `pane` took the keyboard or let it go.
    func keyboard(_ up: Bool, in pane: TerminalView) {
        if up || pane.session.key == focus, keyboard != up { keyboard = up }
    }

    /// `key`, with the modifiers held.
    func press(_ key: KeyPress) {
        pane?.type(key.act(held: held))
        held = []
    }

    /// A key a hardware keyboard pressed, with its own modifiers and those held.
    func press(_ key: KeyPress, with modifiers: HeldModifiers) {
        pane?.type(key.act(held: modifiers.union(held)))
        held = []
    }

    /// A key of the bar's middle capsule: a modifier held or let go, a key pressed, or the
    /// clipboard pasted.
    func tap(_ key: AccessoryKey) {
        touched()
        if let holds = key.holds {
            held.formSymmetricDifference(holds)
        } else if let press = key.press {
            self.press(press)
        } else if let text = UIPasteboard.general.string {
            paste(text)
        }
    }

    /// An arrow of the bar's D-pad.
    func tap(_ arrow: Arrow) {
        touched()
        press(arrow.press)
    }

    /// `text` pasted, as the terminal's program reads a paste.
    func paste(_ text: String) {
        pane?.type(.paste(text))
        held = []
    }

    /// `chord`, a key the engine reads by its words, `ctrl+c`, as the bar's shortcuts send them.
    func send(_ chord: String) {
        touched()
        pane?.type(.key(chord))
        held = []
    }

    private func touched() {
        if haptics { feel.impactOccurred() }
    }
}
