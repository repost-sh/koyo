import KoyoPhone
import KoyoWire
import Observation
import SwiftUI

/// Split-tab keyboard focus and per-pane composer height coordinator for `TabPanes`.
///
/// Says which pane of the tab the person is on as they swipe and touch the pane strip: a terminal
/// (`TerminalInput.focus`), or a chat (`focusedChat`), which has the keyboard while they want it
/// up (`TerminalInput.wanted`), the intent the tab's terminal and chat panes share. A swipe from a
/// terminal to a chat with the keyboard up leaves it with the terminal until the swipe lands, so
/// the chat's `UITextView` taking it doesn't interrupt the scroll; then the chat takes it.
@MainActor
@Observable
final class PaneFocus {
    /// Context supplied to `transition(to:in:phase:)` describing the split tab being navigated.
    struct Context {
        let tab: SessionTab
        let terminals: PaneTerminals
    }

    /// Whether focus is preparing ahead of an animated switch or completing once scrolling settles.
    enum Phase {
        case preparing
        case landed
    }

    var composerHeights: [TabPane: CGFloat] = [:]
    /// The chat pane the person is on; nil while they're on any other.
    var focusedChat: TabPane?
    @ObservationIgnored private var pendingChatFocus: TabPane?
    @ObservationIgnored var lastPage: TabPage?

    /// Whether the keyboard is up in this split tab: the person wants it, the screen shows, and
    /// they're on a terminal or a chat pane.
    func keyboardUp(with input: TerminalInput) -> Bool {
        input.keyboardUp && (input.focus != nil || focusedChat != nil)
    }

    /// Whether the chat pane `pane` has the keyboard: the person is on it and wants it up, while
    /// the screen shows.
    func keyboard(of pane: TabPane, with input: TerminalInput) -> Bool {
        focusedChat == pane && input.keyboardUp
    }

    /// The composer of the chat pane `pane` took the keyboard or let it go: taken, the person
    /// touched it and is on it; let go on the pane they're on, they put it away
    /// (`TerminalInput.chat(took:)`). A pane they're not on letting it go changes nothing.
    func setChatKeyboard(_ pane: TabPane, up: Bool, input: TerminalInput) {
        if up {
            if focusedChat != pane { focusedChat = pane }
        } else if focusedChat != pane {
            return
        }
        input.chat(took: up)
    }

    /// Records the latest measured `Composer` height for `pane` when it changes.
    func setComposerHeight(_ height: CGFloat, for pane: TabPane) {
        if composerHeights[pane] != height {
            composerHeights[pane] = height
        }
    }

    /// Drops state tracked for panes that are no longer part of the tab: the chat the person was
    /// on takes the keyboard with it.
    func prune(keeping panes: Set<TabPane>, input: TerminalInput) {
        for gone in Set(composerHeights.keys).subtracting(panes) {
            composerHeights.removeValue(forKey: gone)
        }
        if let active = focusedChat, !panes.contains(active) {
            focusedChat = nil
            input.chat(took: false)
        }
        if let pending = pendingChatFocus, !panes.contains(pending) {
            pendingChatFocus = nil
        }
    }

    /// The person is on `page` now, as the tab opens on it, or a swipe or a touch on the strip
    /// takes them there: a terminal takes the keys at once, and the keyboard while they want it
    /// up; a chat takes the keyboard, once the swipe lands when a terminal has it; a page that
    /// types nothing lets it go.
    func transition(to page: TabPage, in context: Context, phase: Phase) {
        lastPage = page
        let input = context.terminals.input
        let info = context.tab.info(page)
        pendingChatFocus = nil
        if let info, let handle = info.terminal {
            if focusedChat != nil { focusedChat = nil }
            context.terminals.activate(TerminalKey(host: context.tab.host, terminal: handle))
        } else if let pane = page.pane, info?.chat != nil {
            if phase == .preparing, input.focus != nil, input.keyboardUp {
                pendingChatFocus = pane
            } else {
                input.leaveTerminals()
                if focusedChat != pane { focusedChat = pane }
            }
        } else {
            if focusedChat != nil { focusedChat = nil }
            input.dismiss()
        }
    }
}
