import KoyoWire
import SwiftUI

/// The header both zooms of the switcher share: `✕` in `<`'s place while zoomed out, the tab's
/// badge, title and worktree, `width` wide, and its menu, which makes a terminal or a chat in its
/// worktree, stops a chat's turn while one works, closes it, and opens Settings.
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

    var body: some ToolbarContent {
        if closeShown {
            ToolbarItem(placement: .topBarLeading) {
                Button(Words.close, systemImage: "xmark") { settle(0) }
                    .accessibilityIdentifier("close-switcher")
            }
        }
        SessionToolbar(width: width) {
            if let found {
                SessionHeader(session: found.session, host: found.host, place: found.place) {
                    chosen in
                    choose(chosen)
                } overview: {
                    settle(1)
                }
            }
        } actions: {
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
                    Button(found.session.closing, systemImage: "xmark") {
                        closeTab(found.session)
                    }
                }
            }
            SettingsMenuSection()
        }
    }
}
