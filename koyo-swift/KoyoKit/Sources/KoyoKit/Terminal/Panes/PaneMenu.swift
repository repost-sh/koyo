import KoyoWire
import SwiftUI

/// What a session's menu does to the tab of a Mac's layout that shows it, as Rex's and the Mac's
/// menus do: Split Pane, a new terminal or a new chat beside the pane shown, and Close Pane; Move
/// Tab a place to the left or the right along its worktree's tabs, and Close Tab. Each is the
/// Mac's own operation, which its window and every other device then show.
struct PaneMenu: View {
    let tab: MacTab
    let worktree: Worktree
    @Environment(Navigator.self) private var navigator

    var body: some View {
        let panes = navigator.panes
        let shown = panes.shown.shown(in: tab)
        Section {
            Menu(Words.splitPane, systemImage: "rectangle.split.2x1") {
                Button(Words.paneKind(.terminal), systemImage: PaneKind.terminal.symbol) {
                    Task { await panes.split(shown, of: tab, with: .terminal, in: worktree) }
                }
                Button(Words.paneKind(.chat), systemImage: PaneKind.chat.symbol) {
                    Task { await panes.split(shown, of: tab, with: .chat, in: worktree) }
                }
            }
            Button(Words.closePane, systemImage: "xmark.rectangle") {
                Task { await panes.close(shown, of: tab) }
            }
        }
        Section {
            Menu(Words.moveTab, systemImage: "arrow.left.arrow.right") {
                Button(Words.moveLeft, systemImage: "arrow.left") {
                    Task { await panes.move(tab, by: -1) }
                }
                .disabled(tab.place == 0)
                Button(Words.moveRight, systemImage: "arrow.right") {
                    Task { await panes.move(tab, by: 1) }
                }
                .disabled(tab.place + 1 >= tab.count)
            }
            Button(Words.closeTab, systemImage: "xmark.square") {
                Task { await panes.close(shown, of: tab, whole: true) }
            }
        }
    }
}
