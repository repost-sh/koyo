import KoyoWire

/// A terminal of a Mac's tab moved between its worktree's terminal group and a pane of its own, as
/// a session's menu offers it for the page shown, in the Mac's words: a terminal of the group out
/// into a tab of its own right after the group's, Move to New Tab; one of its own back in the
/// group, Move to Terminal Group. Either is the Mac's own operation, and the page shown after it
/// is the terminal's where it went.
enum TerminalMove: Hashable, Sendable {
    /// The terminal `terminal` out of `group`, the group's pane.
    case toNewTab(group: UInt64, terminal: String)
    /// The terminal `terminal`, which `pane` shows on its own, back in the group.
    case toGroup(pane: UInt64, terminal: String)

    /// The move the page `info` offers of its terminal, as the core says; nil for one of none.
    init?(_ info: PaneInfo) {
        guard let moves = info.moves, let terminal = info.terminal else { return nil }
        switch moves {
        case .newTab: self = .toNewTab(group: info.pane, terminal: terminal)
        case .group: self = .toGroup(pane: info.pane, terminal: terminal)
        }
    }

    /// The terminal it moves, by its handle.
    var terminal: String {
        switch self {
        case .toNewTab(_, let terminal), .toGroup(_, let terminal): terminal
        }
    }

    /// What asks the Mac to move it.
    var act: PaneAct {
        switch self {
        case .toNewTab(let group, let terminal): .detach(pane: group, terminal: terminal)
        case .toGroup(let pane, _): .attach(pane: pane)
        }
    }

    /// The page the terminal is once the Mac answers with `place`: the pane of its new tab, or its
    /// page in the group, whose pane the Mac answers with.
    func landed(at place: PanePlace) -> TabPane {
        switch self {
        case .toNewTab: .pane(place.pane)
        case .toGroup(_, let terminal): .grouped(place.pane, terminal: terminal)
        }
    }

    /// What a menu calls it, as the Mac's does.
    var words: String {
        switch self {
        case .toNewTab: Words.moveToNewTab
        case .toGroup: Words.moveToTerminalGroup
        }
    }

    /// The symbol a menu draws it with.
    var symbol: String {
        switch self {
        case .toNewTab: "macwindow.badge.plus"
        case .toGroup: "rectangle.stack"
        }
    }
}
