import SwiftUI

/// The top of a session's screen, over what it shows: `header` right after the back button, on glass
/// of its own, as wide as it is up to `width`, and on the right the session's menu, `actions`,
/// behind a round glass button.
struct SessionToolbar<Header: View, Actions: View>: ToolbarContent {
    let width: CGFloat
    @ViewBuilder let header: () -> Header
    @ViewBuilder let actions: () -> Actions

    var body: some ToolbarContent {
        ToolbarItem(placement: .topBarLeading) {
            Within(width: width) { header() }
                .padding(.leading, Metrics.Page.headerNudge)
        }
        .sharedBackgroundVisibility(.hidden)
        SessionMenu(actions: actions)
    }
}

/// Lays out what it holds as wide as it is, up to `width`, whatever it's offered: a navigation bar
/// asks its items for the least they take and gives them that, and leaves out one that's wider than
/// it has room for.
private struct Within: Layout {
    let width: CGFloat

    func sizeThatFits(
        proposal: ProposedViewSize,
        subviews: Subviews,
        cache: inout ()
    ) -> CGSize {
        subviews.first?.sizeThatFits(ProposedViewSize(width: width, height: proposal.height))
            ?? .zero
    }

    func placeSubviews(
        in bounds: CGRect,
        proposal: ProposedViewSize,
        subviews: Subviews,
        cache: inout ()
    ) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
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
            .tint(.primary)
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
