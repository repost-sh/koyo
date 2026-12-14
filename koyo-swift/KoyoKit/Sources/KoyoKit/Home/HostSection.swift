import KoyoWire
import SwiftUI

/// A host on the home: its glyph, its name, how it stands while it isn't connected, and its
/// menu, which makes a chat or a terminal in any worktree it holds; then what failed there, if
/// something did; then each of its worktrees with sessions open, and those whose container is
/// being made, or "No sessions".
struct HostSection: View {
    let host: Directory.Host
    let projects: [Project]
    /// What asking the host something last failed with, in the phone's words.
    let failure: String?
    @Binding var folded: Set<String>
    /// Told what making a session on the host came to: its failure, or nil.
    let made: (PhoneFailure?) -> Void
    @Environment(Navigator.self) private var navigator

    var body: some View {
        VStack(alignment: .leading, spacing: Metrics.Home.hostGap) {
            HStack(spacing: Metrics.Home.hostNameGap) {
                Image(systemName: host.device.glyph)
                    .font(Metrics.Home.hostGlyph)
                    .foregroundStyle(Palette.muted)
                    .frame(width: Metrics.Home.badge.width, alignment: .leading)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    FittedTitle(title: host.device.name)
                        .font(Metrics.Home.hostName)
                    if let standing = Words.beside(host.device) {
                        Standing(words: standing, working: host.device.state == .reconnecting)
                            .font(.footnote)
                            .foregroundStyle(Palette.muted)
                    }
                }
                .accessibilityElement(children: .combine)
                .accessibilityAddTraits(.isHeader)
                Spacer()
                Menu {
                    MakeMenu(title: Words.makeChat, projects: projects, host: host.id) { worktree in
                        made(await navigator.makeChat(in: worktree))
                    }
                    MakeMenu(title: Words.makeTerminal, projects: projects, host: host.id) {
                        worktree in
                        made(await navigator.makeTerminal(in: worktree))
                    }
                    let checkouts = projects.compactMap { project in
                        project.checkout(on: host.id).map { (project, $0) }
                    }
                    if !checkouts.isEmpty {
                        Menu(Words.newWorktree) {
                            ForEach(checkouts, id: \.1.id) { project, checkout in
                                Button(project.name) {
                                    navigator.newWorktree(of: project, from: checkout)
                                }
                            }
                        }
                    }
                } label: {
                    Image(systemName: "ellipsis")
                        .font(Metrics.Home.hostMore)
                        .foregroundStyle(Palette.muted)
                        .frame(width: 44, height: 44)
                        .contentShape(.rect)
                }
                .accessibilityLabel(Words.more)
                .accessibilityIdentifier("host-menu-\(host.device.name)")
            }
            .foregroundStyle(.primary)
            .padding(.leading, Metrics.Home.inset)
            .padding(.trailing, 3.5)
            if let failure {
                Text(failure)
                    .font(.footnote)
                    .foregroundStyle(Palette.muted)
            }
            if host.places.isEmpty, host.making.isEmpty {
                Text(Words.noSessions)
                    .font(Metrics.Home.title)
                    .foregroundStyle(Palette.muted)
                    .padding(.leading, Metrics.Home.inset)
                    .padding(.top, Metrics.Home.emptyTop)
            }
            ForEach(host.places + host.making) { place in
                WorktreeSection(
                    place: place,
                    project: projects.first { $0.worktrees.contains(place.worktree) },
                    folded: Binding(
                        get: { folded.contains(place.id) },
                        set: { if $0 { folded.insert(place.id) } else { folded.remove(place.id) } }
                    ),
                    made: made
                )
            }
        }
    }
}

/// A submenu that makes a session in one of `host`'s worktrees, by project, in the order the
/// pool lists them.
private struct MakeMenu: View {
    let title: String
    let projects: [Project]
    let host: DeviceKey
    let make: (Worktree) async -> Void

    var body: some View {
        Menu(title) {
            ForEach(projects) { project in
                let here = project.worktrees.filter { $0.host == host }
                if !here.isEmpty {
                    Section(project.name) {
                        ForEach(here) { worktree in
                            Button(worktree.head.shown) { Task { await make(worktree) } }
                        }
                    }
                }
            }
        }
    }
}
