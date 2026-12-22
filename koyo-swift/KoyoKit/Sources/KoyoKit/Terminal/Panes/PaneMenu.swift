import KoyoWire
import SwiftUI

/// What a session's menu does to the tab of a Mac's layout that shows it, as Rex's and the Mac's
/// menus do: Split Pane, a new terminal or a new chat beside the pane shown, or beside the
/// terminal group a terminal shown is in; Move to New Tab for a terminal of the group shown, Move
/// to Terminal Group for a terminal shown in a pane of its own, the page shown next the terminal's
/// where it went; and Close Pane; Move Tab a place to the left or the right along its worktree's
/// tabs, and Close Tab. Each is the Mac's own operation, which its window and every other device
/// then show, but Close Pane on a terminal of a group, which ends that terminal alone on its host,
/// as its session's own Close does, the group staying. On the tab's info, which is always there,
/// it offers to move or close nothing.
struct PaneMenu: View {
    let tab: SessionTab
    let mac: MacTab
    let worktree: Worktree
    /// Closes the session of the pane shown, as its own Close does.
    let closeSession: () -> Void
    @Environment(Navigator.self) private var navigator

    var body: some View {
        let panes = navigator.panes
        let shown = panes.shown.pane(of: tab)
        let closes = panes.shown.page(of: tab) != .info
        Section {
            Menu(Words.splitPane, systemImage: "rectangle.split.2x1") {
                Button(Words.paneKind(.terminal), systemImage: PaneKind.terminal.symbol) {
                    Task { await panes.split(shown.pane, of: mac, with: .terminal, in: worktree) }
                }
                Button(Words.paneKind(.chat), systemImage: PaneKind.chat.symbol) {
                    Task { await panes.split(shown.pane, of: mac, with: .chat, in: worktree) }
                }
            }
            if closes, let move = tab.info(shown).flatMap(TerminalMove.init) {
                Button(move.words, systemImage: move.symbol) {
                    Task { await navigator.move(move, of: mac) }
                }
            }
            if closes {
                Button(Words.closePane, systemImage: "xmark.rectangle") {
                    switch shown {
                    case .pane(let pane): Task { await panes.close(pane, of: mac) }
                    case .grouped: closeSession()
                    }
                }
            }
        }
        Section {
            Menu(Words.moveTab, systemImage: "arrow.left.arrow.right") {
                Button(Words.moveLeft, systemImage: "arrow.left") {
                    Task { await panes.move(mac, by: -1) }
                }
                .disabled(mac.place == 0)
                Button(Words.moveRight, systemImage: "arrow.right") {
                    Task { await panes.move(mac, by: 1) }
                }
                .disabled(mac.place + 1 >= mac.count)
            }
            if closes {
                Button(Words.closeTab, systemImage: "xmark.square") {
                    Task { await panes.close(shown.pane, of: mac, whole: true) }
                }
            }
        }
    }
}
