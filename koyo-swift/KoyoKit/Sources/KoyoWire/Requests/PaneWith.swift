import Foundation

/// What the phone does to a Mac's layout (`koyo_phone::PaneAct`), as its person does it.
package enum PaneAct: Encodable, Hashable, Sendable {
    /// Splits `pane` at `edge`, the new pane showing `with`: answered with where it is.
    case split(pane: UInt64, edge: PaneEdge, with: PaneWith)
    /// Closes `pane`; refused for a chat at work unless `discard`, once the phone's person said
    /// so. Answered with what brings it back.
    case close(pane: UInt64, discard: Bool)
    /// Closes the tab of `pane`, as `close` closes a pane.
    case closeTab(pane: UInt64, discard: Bool)
    /// Brings back what the close `closed` took, where it was.
    case reopen(closed: UInt64)
    /// Moves the tab of `pane` to the place `to`, from 0.
    case moveTab(pane: UInt64, to: Int)
    /// Puts `pane`, a terminal of its own, back in its worktree's terminal group: answered with
    /// where the group is.
    case attach(pane: UInt64)
    /// Takes the terminal `terminal` out of `pane`, the terminal group that holds it, into a tab of
    /// its own right after the group's: answered with where it is.
    case detach(pane: UInt64, terminal: String)

    private struct Split: Encodable {
        let pane: UInt64
        let edge: PaneEdge
        let with: PaneWith
    }

    private struct Closing: Encodable {
        let pane: UInt64
        let discard: Bool
    }

    private struct Moving: Encodable {
        let pane: UInt64
        let to: Int
    }

    private struct Detaching: Encodable {
        let pane: UInt64
        let terminal: String
    }

    package func encode(to encoder: any Encoder) throws {
        switch self {
        case .split(let pane, let edge, let with):
            try encoder.variant("split", Split(pane: pane, edge: edge, with: with))
        case .close(let pane, let discard):
            try encoder.variant("close", Closing(pane: pane, discard: discard))
        case .closeTab(let pane, let discard):
            try encoder.variant("close_tab", Closing(pane: pane, discard: discard))
        case .reopen(let closed): try encoder.variant("reopen", ["closed": closed])
        case .moveTab(let pane, let to): try encoder.variant("move_tab", Moving(pane: pane, to: to))
        case .attach(let pane): try encoder.variant("attach", ["pane": pane])
        case .detach(let pane, let terminal):
            try encoder.variant("detach", Detaching(pane: pane, terminal: terminal))
        }
    }
}

/// What a new pane of a Mac's layout shows (`koyo_phone::PaneWith`): a terminal, by its handle,
/// or a chat, by its thread's id, which the phone opened or made already on the worktree's host.
package enum PaneWith: Encodable, Hashable, Sendable {
    case terminal(String)
    case chat(String)

    package func encode(to encoder: any Encoder) throws {
        switch self {
        case .terminal(let handle): try encoder.variant("terminal", handle)
        case .chat(let thread): try encoder.variant("chat", thread)
        }
    }
}

/// The side of a pane a split puts the new pane on.
package enum PaneEdge: String, Encodable, Hashable, Sendable {
    case left, right, top, bottom
}
