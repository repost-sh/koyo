import KoyoPhone
import KoyoWire
import Observation
import SwiftUI

/// Split-tab keyboard focus and per-pane composer height coordinator for `TabPanes`.
///
/// Owns cross-pane keyboard handoff between terminal panes (`TerminalInput`) and chat panes
/// (`ChatPage`) so keyboard focus transitions cleanly across swipes and pane-strip taps without
/// invalidating `TabPanes` or sibling panes.
@MainActor
@Observable
final class PaneFocus {
    /// Context supplied to `transition(to:in:phase:)` describing the split tab being navigated.
    struct Context {
        let tab: MacTab
        let host: DeviceKey
        let terminals: PaneTerminals
        let upClose: Bool
    }

    /// Whether focus is preparing ahead of an animated switch or completing once scrolling settles.
    enum Phase {
        case preparing
        case landed
    }

    var composerHeights: [UInt64: CGFloat] = [:]
    var focusedChat: UInt64?
    @ObservationIgnored private var pendingChatFocus: UInt64?
    @ObservationIgnored var lastPane: UInt64?

    /// Whether either a terminal or a chat pane in this split tab currently owns the soft keyboard.
    func keyboardUp(with input: TerminalInput) -> Bool {
        input.keyboard || focusedChat != nil
    }

    /// Updates chat keyboard ownership for `pane`, skipping redundant `@Observable` notifications.
    func setChatKeyboard(_ pane: UInt64, up: Bool) {
        if up {
            if focusedChat != pane { focusedChat = pane }
        } else if focusedChat == pane {
            focusedChat = nil
        }
    }

    /// Records the latest measured `Composer` height for `pane` when it changes.
    func setComposerHeight(_ height: CGFloat, for pane: UInt64) {
        if composerHeights[pane] != height {
            composerHeights[pane] = height
        }
    }

    /// Clears chat keyboard ownership when zooming out to the overview.
    func clearChatFocus() {
        if focusedChat != nil { focusedChat = nil }
        pendingChatFocus = nil
    }

    /// Drops state tracked for panes that are no longer part of the tab.
    func prune(keeping panes: Set<UInt64>) {
        for gone in Set(composerHeights.keys).subtracting(panes) {
            composerHeights.removeValue(forKey: gone)
        }
        if let active = focusedChat, !panes.contains(active) {
            focusedChat = nil
        }
        if let pending = pendingChatFocus, !panes.contains(pending) {
            pendingChatFocus = nil
        }
    }

    /// Sets initial terminal focus on mount without popping the keyboard open.
    func activateInitial(
        _ pane: UInt64,
        in tab: MacTab,
        host: DeviceKey,
        terminals: PaneTerminals
    ) {
        lastPane = pane
        if let handle = tab.info(pane)?.terminal {
            terminals.activate(TerminalKey(host: host, terminal: handle), keepKeyboard: false)
        } else {
            terminals.input.resignKeyboard()
        }
    }

    /// Transfers keyboard focus to `pane`: terminals take focus immediately so an outgoing chat
    /// `UITextView` never fights the pager, while terminal-to-chat pill switches defer chat focus
    /// until `phase == .landed` so `UITextView` focus doesn't interrupt the scroll animation.
    func transition(to pane: UInt64, in context: Context, phase: Phase) {
        lastPane = pane
        let pending = phase == .landed && pendingChatFocus == pane
        pendingChatFocus = nil
        let hadKeyboard = context.terminals.input.hasKeyboard || focusedChat != nil || pending
        if let handle = context.tab.info(pane)?.terminal {
            if focusedChat != nil { focusedChat = nil }
            context.terminals.activate(
                TerminalKey(host: context.host, terminal: handle),
                keepKeyboard: hadKeyboard
            )
        } else if context.tab.info(pane)?.chat != nil {
            focusChat(
                pane,
                hadKeyboard: hadKeyboard,
                deferFromTerminal: phase == .preparing,
                in: context
            )
        } else {
            if focusedChat != nil { focusedChat = nil }
            context.terminals.input.resignKeyboard()
            if hadKeyboard { Keyboard.dismiss() }
        }
    }

    private func focusChat(
        _ pane: UInt64,
        hadKeyboard: Bool,
        deferFromTerminal: Bool,
        in context: Context
    ) {
        guard hadKeyboard, context.upClose else {
            context.terminals.input.resignKeyboard()
            return
        }
        if deferFromTerminal, focusedChat == nil {
            pendingChatFocus = pane
        } else if focusedChat != pane {
            focusedChat = pane
        }
    }
}
