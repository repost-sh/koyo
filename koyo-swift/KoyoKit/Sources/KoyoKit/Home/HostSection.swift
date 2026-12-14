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

/// A worktree with sessions open: its name, as Rex names it (the header's `⌄` says which project
/// it's of), a `+` that makes another session or worktree there, and a chevron that folds the card
/// of its sessions away. Held, a worktree that isn't the main checkout offers Delete Worktree.
struct WorktreeSection: View {
    let place: Directory.Place
    let project: Project?
    @Binding var folded: Bool
    let made: (PhoneFailure?) -> Void
    @Environment(Navigator.self) private var navigator

    var body: some View {
        VStack(alignment: .leading, spacing: Metrics.Home.worktreeGap) {
            HStack(spacing: 0) {
                FittedTitle(title: place.name, titleStyle: AnyShapeStyle(Palette.muted))
                    .font(Metrics.Home.worktree)
                Spacer()
                Menu {
                    Button(Words.makeTerminal, systemImage: SessionKind.terminal.symbol) {
                        Task { made(await navigator.makeTerminal(in: place.worktree)) }
                    }
                    Button(Words.makeChat, systemImage: SessionKind.chat.symbol) {
                        Task { made(await navigator.makeChat(in: place.worktree)) }
                    }
                    if let project, let checkout = project.base(near: place.worktree.host) {
                        Divider()
                        Button(Words.newWorktree, systemImage: "arrow.triangle.branch") {
                            navigator.newWorktree(of: project, from: checkout)
                        }
                    }
                } label: {
                    Image(systemName: "plus.circle")
                        .font(Metrics.Home.plus)
                        .frame(width: Metrics.Home.worktreeButton, height: 40)
                        .contentShape(.rect)
                }
                .accessibilityLabel(Words.newSession)
                .accessibilityIdentifier("new-\(place.project)-\(place.name)")
                Button {
                    withAnimation(.snappy) { folded.toggle() }
                } label: {
                    Image(systemName: "chevron.down")
                        .font(Metrics.Home.fold)
                        .rotationEffect(.degrees(folded ? -90 : 0))
                        .frame(width: Metrics.Home.worktreeButton, height: 40)
                        .contentShape(.rect)
                }
                .accessibilityLabel(folded ? Words.expand : Words.collapse)
            }
            .foregroundStyle(Palette.muted)
            .padding(.leading, Metrics.Home.inset - 0.7)
            .padding(.trailing, Metrics.Home.worktreeTrailing)
            .contextMenu {
                if !place.worktree.main, let checkout = project?.checkout(on: place.worktree.host) {
                    Button(Words.deleteWorktree, systemImage: "trash", role: .destructive) {
                        navigator.deleteWorktree(place.worktree, of: checkout)
                    }
                }
            }
            if let said = place.worktree.said {
                ContainerLine(said: said, failed: place.worktree.container == .failed)
                    .padding(.leading, Metrics.Home.inset)
            }
            if !folded, !place.sessions.isEmpty {
                VStack(spacing: 0) {
                    ForEach(Array(place.sessions.enumerated()), id: \.element.id) {
                        index,
                        session in
                        if index > 0 {
                            Divider()
                                .overlay(Palette.hairline)
                                .padding(.leading, 61)
                                .padding(.trailing, 20)
                        }
                        SessionRow(session: session)
                    }
                }
                .card(cornerRadius: Metrics.Home.corners)
            }
        }
    }
}

/// What the Mac's row says of a worktree's container in Cloud: the step of its making under way,
/// beside a spinner, or the one that failed, beside its X.
private struct ContainerLine: View {
    let said: String
    let failed: Bool

    var body: some View {
        Group {
            if failed {
                Label(said, systemImage: "xmark.circle")
                    .foregroundStyle(Palette.failed)
            } else {
                Standing(words: said, working: true)
                    .foregroundStyle(Palette.muted)
            }
        }
        .font(.footnote)
    }
}
