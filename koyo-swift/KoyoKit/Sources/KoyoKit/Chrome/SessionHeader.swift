import SwiftUI

/// What heads a tab's page and the overview, shared by both and still as one turns into the
/// other: the session's badge, stacked for a tab of several panes; its title, the folder it works
/// in after it, quieter; and under them the worktree it's open in, which opens a glass popover of
/// the host's worktrees under their projects, to switch to, then every session, in the overview.
struct SessionHeader: View {
    let session: Session
    var stacked = false
    /// The host's worktrees with sessions open, and the one the session is in; nil while it's in
    /// none the pool lists.
    let host: Directory.Host?
    let place: Directory.Place?
    let choose: (Directory.Place) -> Void
    let overview: () -> Void
    @State private var listing = false

    var body: some View {
        HStack(spacing: Metrics.Header.badgeGap) {
            SessionBadge(
                kind: session.badge,
                size: Metrics.Header.badge,
                stack: stacked ? .above : nil
            )
            VStack(alignment: .leading, spacing: 1) {
                FittedTitle(title: session.title, place: session.place)
                    .font(Metrics.Header.title)
                    .accessibilityAddTraits(.isHeader)
                if let place, let host {
                    Button {
                        listing = true
                    } label: {
                        HStack(spacing: 4) {
                            Text(place.name)
                            Image(systemName: "chevron.down")
                                .font(.system(size: 10, weight: .semibold))
                        }
                        .font(Metrics.Header.subtitle)
                        .foregroundStyle(Palette.muted)
                        .lineLimit(1)
                        .fixedSize()
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(place.name)
                    .accessibilityHint(Words.worktreesHere)
                    .accessibilityIdentifier("worktree-menu")
                    .popover(isPresented: $listing) {
                        WorktreeSwitcher(host: host, current: place.id) { chosen in
                            listing = false
                            choose(chosen)
                        } overview: {
                            listing = false
                            overview()
                        }
                        .presentationCompactAdaptation(.popover)
                    }
                }
            }
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}

/// A host's worktrees with sessions open, on a glass popover at the host popover's measures: under
/// each project's name its worktrees, the one showing checked, each switching to itself; then every
/// session, in the overview. Two worktrees of one name are told apart by the projects they're under.
struct WorktreeSwitcher: View {
    let host: Directory.Host
    let current: String
    let choose: (Directory.Place) -> Void
    let overview: () -> Void

    /// The host's worktrees by project, in the order the home lists them.
    private var projects: [(name: String, places: [Directory.Place])] {
        host.places.reduce(into: []) { projects, place in
            if let at = projects.firstIndex(where: { $0.name == place.project }) {
                projects[at].places.append(place)
            } else {
                projects.append((place.project, [place]))
            }
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(projects, id: \.name) { project in
                Text(project.name)
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(Palette.muted)
                    .padding(.top, 8)
                    .accessibilityAddTraits(.isHeader)
                ForEach(project.places) { place in
                    Button {
                        choose(place)
                    } label: {
                        HStack(spacing: Metrics.Overview.popoverGap) {
                            Image(systemName: "arrow.triangle.branch")
                                .font(Metrics.Overview.popoverGlyph)
                                .frame(
                                    width: Metrics.Overview.popoverGlyphWidth,
                                    alignment: .leading
                                )
                                .accessibilityHidden(true)
                            FittedTitle(title: place.name)
                            Spacer(minLength: 12)
                            if place.id == current {
                                Image(systemName: "checkmark")
                                    .font(Metrics.Overview.popoverCheck)
                                    .accessibilityHidden(true)
                            }
                        }
                        .frame(height: Metrics.Overview.popoverRow)
                        .contentShape(.rect)
                    }
                    .accessibilityAddTraits(place.id == current ? .isSelected : [])
                    .accessibilityIdentifier("worktree-\(project.name)-\(place.name)")
                }
            }
            Divider()
                .padding(.vertical, Metrics.Overview.popoverDivider)
            Button(action: overview) {
                HStack(spacing: Metrics.Overview.popoverGap) {
                    Image(systemName: "square.grid.2x2")
                        .font(Metrics.Overview.popoverGlyph)
                        .frame(width: Metrics.Overview.popoverGlyphWidth, alignment: .leading)
                        .accessibilityHidden(true)
                    Text(Words.allSessions)
                    Spacer(minLength: 0)
                }
                .frame(height: Metrics.Overview.popoverRow)
                .contentShape(.rect)
            }
            .accessibilityIdentifier("all-sessions")
        }
        .font(Metrics.Overview.popoverFont)
        .buttonStyle(.plain)
        .padding(.leading, Metrics.Overview.popoverLeading)
        .padding(.trailing, Metrics.Overview.popoverTrailing)
        .padding(.vertical, 8)
        .frame(width: Metrics.Overview.popoverWidth)
    }
}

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
        ToolbarItem(placement: .topBarTrailing) {
            Menu(content: actions) {
                Label(Words.more, systemImage: "ellipsis")
            }
            .accessibilityIdentifier("session-menu")
        }
    }
}

extension Session {
    /// The symbol a menu names it with.
    var symbol: String {
        switch self {
        case .chat: "bubble.left"
        case .terminal: "apple.terminal"
        }
    }
}
