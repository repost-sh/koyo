import KoyoPhone
import KoyoWire
import SwiftUI

/// The header of a session up close, `width` wide, while it `shown`: a button back to the home as
/// it shows, then the tab's badge, stacked for a tab of a Mac's layout with several panes, and
/// title, and under them its worktree. Its menu makes a terminal or a chat in the tab's worktree,
/// stops a chat's turn while one works, closes it, and opens Settings; for a session a tab of a
/// Mac's layout shows, it splits and closes the pane shown and moves and closes the tab too
/// (`PaneMenu`), and closing the session is called so. On the tab's info, which is always there,
/// nothing is offered to close, and it names the chat the info is about. Zoomed out there's none,
/// as the home's list has none: the overview's page is headed by its repository's name as the list
/// is.
struct SwitcherToolbar: ToolbarContent {
    /// The tab's session where the pool lists it.
    let found: Directory.Found?
    /// The repositories shown with sessions open, which the header's popover lists.
    let repos: [Directory.Repo]
    /// Whether the space is up close, from a pinch's way past halfway in until it leaves.
    let shown: Bool
    let width: CGFloat
    /// Back to the home as it shows, from up close (`TabSpace` is not pushed on a navigation
    /// stack; `SessionScreen` passes nil to keep the native back button and swipe-back).
    var back: (() -> Void)?
    let overview: () -> Void
    let choose: (Directory.Place) -> Void
    let make: (SessionKind, Worktree?) -> Void
    let closeTab: (Session) -> Void
    /// Stops the tab's chat's turn; nil while none works.
    let stop: (() -> Void)?
    @Environment(Phone.self) private var phone
    @Environment(Navigator.self) private var navigator

    var body: some ToolbarContent {
        if shown, let found {
            let tab = navigator.panes.tab(showing: found.session.id, in: found.place.worktree)
            let shownSession =
                navigator.panes.headed(in: tab).flatMap { Session.open($0, on: phone) }
                ?? found.session
            let closes = navigator.panes.shown.page(of: tab) != .info
            if let back {
                ToolbarItem(placement: .topBarLeading) {
                    Button(Words.home, systemImage: "chevron.backward", action: back)
                        .accessibilityIdentifier("home-back")
                }
            }
            SessionToolbar(width: width) {
                SessionHeader(
                    session: shownSession,
                    stacked: tab.panes.count > 1,
                    repos: repos,
                    place: found.place
                ) { chosen in
                    choose(chosen)
                } overview: {
                    overview()
                }
            } actions: {
                if let mac = tab.mac {
                    PaneMenu(tab: tab, mac: mac, worktree: found.place.worktree)
                }
                Section {
                    Button(Words.newTab, systemImage: "plus") {
                        make(.terminal, found.place.worktree)
                    }
                    Button(Words.makeChat, systemImage: SessionKind.chat.symbol) {
                        make(.chat, found.place.worktree)
                    }
                }
                Section {
                    if let stop {
                        Button(Words.stop, systemImage: "stop", action: stop)
                    }
                    if closes {
                        Button(
                            tab.mac == nil ? shownSession.closing : Words.closeSession,
                            systemImage: "xmark"
                        ) {
                            closeTab(shownSession)
                        }
                    }
                }
                SettingsMenuSection()
            }
        }
    }
}
