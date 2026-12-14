import KoyoPhone
import KoyoWire
import SwiftUI

/// The header both zooms of the switcher share: `✕` in `<`'s place while zoomed out, the tab's
/// badge, stacked for a tab of a Mac's layout with several panes, its title and worktree, `width`
/// wide, and its menu, which makes a terminal or a chat in its worktree, stops a chat's turn while
/// one works, closes it, and opens Settings; for a session a tab of a Mac's layout shows, it
/// splits and closes the pane shown and moves and closes the tab too (`PaneMenu`), and closing
/// the session is called so.
struct SwitcherToolbar: ToolbarContent {
    /// The tab's session where the pool lists it.
    let found: Directory.Found?
    let closeShown: Bool
    let width: CGFloat
    /// Settles the space on the tab's page, 0, or the overview, 1.
    let settle: (CGFloat) -> Void
    let choose: (Directory.Place) -> Void
    let make: (SessionKind, Worktree?) -> Void
    let closeTab: (Session) -> Void
    /// Stops the tab's chat's turn; nil while none works.
    let stop: (() -> Void)?
    @Environment(Phone.self) private var phone

    var body: some ToolbarContent {
        let paned = found.flatMap {
            MacTab.showing($0.session.id, in: $0.place.worktree, of: phone)
        }
        if closeShown {
            ToolbarItem(placement: .topBarLeading) {
                Button(Words.close, systemImage: "xmark") { settle(0) }
                    .accessibilityIdentifier("close-switcher")
            }
        }
        SessionToolbar(width: width) {
            if let found {
                SessionHeader(
                    session: found.session,
                    stacked: (paned?.panes.count ?? 0) > 1,
                    host: found.host,
                    place: found.place
                ) { chosen in
                    choose(chosen)
                } overview: {
                    settle(1)
                }
            }
        } actions: {
            if let paned, let found {
                PaneMenu(tab: paned, worktree: found.place.worktree)
            }
            Section {
                Button(Words.newTab, systemImage: "plus") {
                    make(.terminal, found?.place.worktree)
                }
                Button(Words.makeChat, systemImage: SessionKind.chat.symbol) {
                    make(.chat, found?.place.worktree)
                }
            }
            .disabled(found == nil)
            if let found {
                Section {
                    if let stop {
                        Button(Words.stop, systemImage: "stop", action: stop)
                    }
                    Button(
                        paned == nil ? found.session.closing : Words.closeSession,
                        systemImage: "xmark"
                    ) {
                        closeTab(found.session)
                    }
                }
            }
            SettingsMenuSection()
        }
    }
}
