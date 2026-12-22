import KoyoPhone
import KoyoWire
import Observation
import UIKit

/// What's typed into a terminal's screen, from the soft keyboard, a hardware one and the key bar
/// alike: the modifiers the bar holds for the next key, and the terminal pane the person is on,
/// which takes the keys; and whether the person wants the keyboard up, which a tab's terminals
/// and chats share (`wanted`). Each key goes to that pane, held modifiers making a chord of it, and
/// lets them go. Only the person raises the keyboard or puts it away: touching a pane, the bar's
/// keyboard key, dragging it down, or moving to a page that types nothing. The pane they're on has
/// it exactly while it shows, the screen hasn't left, and they want it, so it stays as it was as
/// they move between panes and leave the screen and come back: a terminal opened shows with it
/// down.
@MainActor
@Observable
final class TerminalInput {
    /// The modifiers held for the next key.
    private(set) var held: HeldModifiers = []
    /// Whether the person wants the keyboard up, as they last said.
    private(set) var wanted = false
    /// The terminal pane the person is on, which takes the keys; nil while they're on a pane of
    /// the tab that isn't one.
    private(set) var focus: TerminalKey?
    /// Whether the screen has left, when nothing has the keyboard until it's back.
    private(set) var away = false
    /// Whether each key the bar presses is felt.
    @ObservationIgnored var haptics = true
    @ObservationIgnored private var panes: [TerminalKey: Weak<TerminalView>] = [:]
    @ObservationIgnored private let feel = UIImpactFeedbackGenerator(style: .light)

    /// Whether the keyboard is up, as the person wants it, while the screen shows.
    var keyboardUp: Bool {
        wanted && !away
    }

    /// The pane taking keys.
    private var pane: TerminalView? {
        focus.flatMap { panes[$0]?.value }
    }

    /// `pane` shows; while it's the one shown, it takes the keys.
    func shows(_ pane: TerminalView, active: Bool = true) {
        panes[pane.session.key] = Weak(pane)
        if active, focus != pane.session.key { focus = pane.session.key }
    }

    /// `pane` was touched: the person is on it, and wants the keyboard.
    @discardableResult
    func focus(on pane: TerminalView) -> Bool {
        panes[pane.session.key] = Weak(pane)
        if focus != pane.session.key { focus = pane.session.key }
        if away { away = false }
        if !wanted { wanted = true }
        return pane.becomeFirstResponder()
    }

    /// The person moved to the terminal pane `key`, by a swipe or as its tab opens: it takes the
    /// keys, and the keyboard while they want it up, at once while it shows, else as it shows
    /// (`takesKeyboard`); until then the pane that has it keeps it.
    func activate(_ key: TerminalKey) {
        if focus != key { focus = key }
        takeKeyboard()
    }

    /// The person moved to a chat pane: no terminal takes the keys, and the chat's composer takes
    /// the keyboard from the terminal that has it, while they want it up.
    func leaveTerminals() {
        if focus != nil { focus = nil }
    }

    /// The person moved to a page that types nothing: the keyboard goes, and stays down as they
    /// move on.
    func dismiss() {
        if focus != nil { focus = nil }
        guard wanted else { return }
        wanted = false
        Keyboard.dismiss()
    }

    /// A chat's composer, on the pane the person is on, took the keyboard or let it go: theirs to
    /// say, a touch on it, or the keyboard put away.
    func chat(took up: Bool) {
        if up {
            if focus != nil { focus = nil }
            if away { away = false }
        }
        guard !away, wanted != up else { return }
        wanted = up
    }

    /// Opens the soft keyboard for the pane the person is on, falling back to any mounted pane.
    func showKeyboard() {
        if away { away = false }
        if !wanted { wanted = true }
        if let pane, pane.window != nil {
            pane.becomeFirstResponder()
            return
        }
        if let mounted = panes.values.compactMap(\.value).first(where: { $0.window != nil }) {
            focus = mounted.session.key
            mounted.becomeFirstResponder()
        }
    }

    /// Whether the pane of `key` takes the keyboard as it shows: while the person is on it and
    /// wants it up, and the screen shows.
    func takesKeyboard(_ key: TerminalKey) -> Bool {
        !away && focus == key && wanted
    }

    /// The screen leaves: the keyboard goes, and nothing takes it until the screen is back.
    func putAway() {
        guard !away else { return }
        away = true
        pane?.resignFirstResponder()
    }

    /// The screen shows again: the pane the person is on takes the keyboard again, while they
    /// want it up.
    func bringBack() {
        if away { away = false }
        takeKeyboard()
    }

    /// The soft keyboard put away, or brought back for the pane taking keys, as the bar's keyboard
    /// key asks.
    func toggleKeyboard() {
        guard let pane else { return }
        wanted.toggle()
        if wanted {
            pane.becomeFirstResponder()
        } else {
            pane.resignFirstResponder()
        }
    }

    /// `pane` took the keyboard or let it go, as UIKit says. On the pane the person is on, while
    /// the screen shows, that's theirs to say, a touch or the keyboard dragged down or put away
    /// around it, and what they want from now on; anywhere else it's the keyboard moving between
    /// panes, which changes nothing.
    func keyboard(_ up: Bool, in pane: TerminalView) {
        guard !away, pane.session.key == focus, wanted != up else { return }
        wanted = up
    }

    /// The pane taking keys takes the keyboard, while it shows and the person wants it up.
    private func takeKeyboard() {
        guard keyboardUp, let pane, pane.window != nil, !pane.isFirstResponder else { return }
        pane.becomeFirstResponder()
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
