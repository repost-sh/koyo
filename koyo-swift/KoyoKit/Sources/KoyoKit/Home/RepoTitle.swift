import KoyoPhone
import KoyoWire
import SwiftUI

/// A repository's name as it heads its worktrees on the home's list: its name alone, where a
/// host's glyph started, and its menu, which makes a chat or a terminal in any of its worktrees, on
/// whichever host shown holds it, or a new worktree; under its name, each host shown that holds it
/// and is out of reach, its name and how it stands, and what asking a host of it something last
/// failed with. A host being called again is said once for the whole list, by the pill in the
/// home's bar (`ReconnectingPill`). A tap on its name folds its worktrees away and brings them back, a chevron after
/// the name saying which way, and folded it says what goes on in them.
struct RepoTitle: View {
    @Environment(\.palette) private var palette
    let repo: Directory.Repo
    /// What asking each host something last failed with, in the phone's words.
    let failures: [DeviceKey: String]
    /// Told what making a session on a host came to: its failure, or nil.
    let made: (DeviceKey, PhoneFailure?) -> Void
    @Environment(Navigator.self) private var navigator

    var body: some View {
        let folded = navigator.foldedRepos.contains(repo.id)
        HStack(spacing: Metrics.Home.hostNameGap) {
            Button(action: fold) {
                heading(folded: folded)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityHint(folded ? Words.expand : Words.collapse)
            Spacer()
            Menu {
                menu
            } label: {
                Image(systemName: "ellipsis")
                    .font(Metrics.Home.hostMore)
                    .foregroundStyle(palette.muted)
                    .frame(width: Metrics.Home.titleRow, height: Metrics.Home.titleRow)
                    .contentShape(.rect)
            }
            .accessibilityLabel(Words.more)
            .accessibilityIdentifier("repo-menu-\(repo.name)")
        }
        .foregroundStyle(.primary)
        .padding(.leading, Metrics.Home.inset)
        .padding(.trailing, 3.5)
    }

    /// Its name, the chevron after it, and while `folded`, what goes on in its worktrees; and
    /// under its name how its hosts stand.
    private func heading(folded: Bool) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: Metrics.Home.foldGap) {
                FittedTitle(title: repo.name)
                    .font(Metrics.Home.hostName)
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityIdentifier("repo-\(repo.name)")
                FoldChevron(folded: folded)
                    .foregroundStyle(palette.muted)
                    .accessibilityHidden(true)
                if folded {
                    ActivitySign(activity: repo.activity)
                }
            }
            standing
        }
    }

    /// Folds its worktrees away, or brings them back.
    private func fold() {
        withAnimation(.snappy) { navigator.foldedRepos.formSymmetricDifference([repo.id]) }
    }

    /// Under its name, each host shown that holds it and is out of reach, its name and how it
    /// stands, as a host's header said it; and what asking it something last failed with.
    private var standing: some View {
        ForEach(repo.hosts) { host in
            if let standing = Words.outOfReach(host) {
                HStack(spacing: 4) {
                    Text(host.name)
                    Text(standing)
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(Words.named(host))
            }
            if let failure = failures[host.key] {
                Text(failure)
            }
        }
        .font(.footnote)
        .foregroundStyle(palette.muted)
    }

    /// New Chat and New Terminal in any of its worktrees, by host, and New Worktree, read from
    /// the main checkout of a host that holds it, by host when several do.
    @ViewBuilder private var menu: some View {
        MakeMenu(title: Words.makeChat, repo: repo) { worktree in
            made(worktree.host, await navigator.makeChat(in: worktree))
        }
        MakeMenu(title: Words.makeTerminal, repo: repo) { worktree in
            made(worktree.host, await navigator.makeTerminal(in: worktree))
        }
        let checkouts = repo.hosts.compactMap { host in
            repo.project.checkout(on: host.key).map { (host: host, checkout: $0) }
        }
        if checkouts.count > 1 {
            Menu(Words.newWorktree) {
                ForEach(checkouts, id: \.checkout.id) { held in
                    Button(held.host.name, systemImage: held.host.glyph) {
                        navigator.newWorktree(of: repo.project, from: held.checkout)
                    }
                }
            }
        } else if let checkout = repo.hosts.lazy.compactMap({ repo.project.base(near: $0.key) })
            .first
        {
            Button(Words.newWorktree, systemImage: "arrow.triangle.branch") {
                navigator.newWorktree(of: repo.project, from: checkout)
            }
        }
    }
}

/// A submenu that makes a session in one of a repository's worktrees on the hosts shown, under
/// each host's name, in the order the pool lists them.
private struct MakeMenu: View {
    let title: String
    let repo: Directory.Repo
    let make: (Worktree) async -> Void

    var body: some View {
        Menu(title) {
            ForEach(repo.hosts) { host in
                Section(host.name) {
                    ForEach(repo.project.worktrees.filter { $0.host == host.key }) { worktree in
                        Button(worktree.head.shown) { Task { await make(worktree) } }
                    }
                }
            }
        }
    }
}
