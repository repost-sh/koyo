import SwiftUI

/// The top of a session's screen, over what it shows: `header` right after the back button, `width`
/// wide, without glass of its own, and on the right the session's menu, `actions`, behind a round
/// glass button.
struct SessionToolbar<Header: View, Actions: View>: ToolbarContent {
    let width: CGFloat
    @ViewBuilder let header: () -> Header
    @ViewBuilder let actions: () -> Actions

    var body: some ToolbarContent {
        ToolbarItem(placement: .topBarLeading) {
            header()
                .frame(width: width, alignment: .leading)
                .padding(.leading, Metrics.Page.headerNudge)
        }
        .sharedBackgroundVisibility(.hidden)
        SessionMenu(actions: actions)
    }
}

/// A session's menu, `actions`, behind a round glass button on the right of its screen's top.
struct SessionMenu<Actions: View>: ToolbarContent {
    @ViewBuilder let actions: () -> Actions

    var body: some ToolbarContent {
        ToolbarItem(placement: .topBarTrailing) {
            Menu(content: actions) {
                Label(Words.more, systemImage: "ellipsis")
            }
            .accessibilityIdentifier("session-menu")
        }
    }
}

/// The last section of a session's menu: Settings, over everything.
struct SettingsMenuSection: View {
    @Environment(Navigator.self) private var navigator

    var body: some View {
        Section {
            Button(Words.settings, systemImage: "gear") { navigator.settings = true }
        }
    }
}
