import KoyoPhone
import KoyoWire

extension Directory {
    /// A row of a worktree's card on the home, as the core arranged it (`HomeRow`): a tab of the
    /// Mac's layout of it with several pages, a split or a terminal group, or both; or a session on
    /// a row of its own, with the move its menu offers of a terminal alone in its tab.
    enum Row: Identifiable, Equatable {
        case tab(Tab)
        case session(Session, moving: Moving?)

        /// `row` of the worktree `key` names, holding the sessions of it `keeps` keeps; nil while
        /// it keeps none.
        init?(_ row: HomeRow, key: LayoutKey, keeping keeps: (Session) -> Bool) {
            switch row {
            case .tab(let tab):
                guard let tab = Tab(tab, key: key, holding: tab.sessions.filter(keeps)) else {
                    return nil
                }
                self = .tab(tab)
            case .session(let session, let toGroup):
                guard keeps(session) else { return nil }
                self = .session(session, moving: toGroup.map { Moving($0, key: key) })
            }
        }

        /// Which row it is: that of its session, or of the first of its tab's.
        var id: SessionID {
            switch self {
            case .tab(let tab): tab.first.id
            case .session(let session, _): session.id
            }
        }

        /// The sessions it holds, in its order.
        var sessions: [Session] {
            switch self {
            case .tab(let tab): tab.sessions
            case .session(let session, _): [session]
            }
        }
    }

    /// The move a session's row offers of its terminal, alone in a tab of a Mac's layout in a pane
    /// of its own: back in its worktree's terminal group. The Mac the move is asked of, the
    /// worktree whose layout it is, and the move.
    struct Moving: Equatable {
        let mac: DeviceKey
        let key: LayoutKey
        let move: TerminalMove

        /// The move `toGroup` says, of the layout of the worktree `key` names.
        init(_ toGroup: ToGroup, key: LayoutKey) {
            mac = toGroup.mac
            self.key = key
            move = .toGroup(pane: toGroup.pane, terminal: toGroup.terminal)
        }
    }

    /// A tab of a Mac's layout on a row of its own: the tab, found by its place and opened on the
    /// page the Mac shows of it; its first pane, by which the Mac's operations name it; the
    /// sessions of it the card lists, in its order, the first and the rest; and, for a terminal
    /// group alone, the group's title, which the Mac's sidebar names it by.
    struct Tab: Equatable {
        let mac: MacTab
        let pane: UInt64
        let first: Session
        let rest: [Session]
        let groupTitle: String?

        /// The tab `row` of the worktree `key` names, holding `sessions` of those the card lists;
        /// nil for one holding none, and one of no page.
        init?(_ row: HomeTab, key: LayoutKey, holding sessions: [Session]) {
            guard let first = sessions.first, let pane = row.tab.pages.first?.pane,
                let mac = MacTab(row, key: key)
            else { return nil }
            self.mac = mac
            self.pane = pane
            self.first = first
            rest = Array(sessions.dropFirst())
            groupTitle = row.group
        }

        /// The sessions of it the card lists.
        var sessions: [Session] { [first] + rest }

        /// What goes on in its sessions, all of it.
        var activity: Activity { sessions.map(\.activity).together }

        /// Whether it's a terminal group and nothing else, whose own title it's called by.
        var isGroup: Bool { groupTitle != nil }

        /// What its row is called: a terminal group alone by its own title, as the Mac's sidebar
        /// calls it; else by its session `headed`, as a session's screen heads the tab.
        func title(headed: SessionID?) -> String {
            groupTitle ?? session(headed: headed).title
        }

        /// Its session `headed`, as a session's screen heads the tab by it, while the card lists it;
        /// else the first, as the screen of a session heads it by that session.
        func session(headed: SessionID?) -> Session {
            sessions.first { $0.id == headed } ?? first
        }

        /// How the UI tests find it: `terminal-group-<pane>` for a terminal group, else
        /// `tab-<pane>`, by its first pane.
        var accessibilityID: String {
            isGroup ? "terminal-group-\(pane)" : "tab-\(pane)"
        }
    }
}
