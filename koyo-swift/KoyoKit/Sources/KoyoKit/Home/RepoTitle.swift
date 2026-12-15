import KoyoPhone
import KoyoWire
import SwiftUI

/// A repository's name as it heads its worktrees, one view on the home's list and on the
/// overview's page alike, so the eye switching between them moves nothing: its name alone, where a
/// host's glyph started, and its menu, which makes a chat or a terminal in any of its worktrees, on
/// whichever host shown holds it, or a new worktree; under its name, each host shown that holds it
/// and isn't connected, its name and how it stands, and what asking a host of it something last
/// failed with.
struct RepoTitle: View {
    let repo: Directory.Repo
    /// What asking each host something last failed with, in the phone's words.
    let failures: [DeviceKey: String]
    /// Told what making a session on a host came to: its failure, or nil.
    let made: (DeviceKey, PhoneFailure?) -> Void
    @Environment(Navigator.self) private var navigator

    var body: some View {
        HStack(spacing: Metrics.Home.hostNameGap) {
            VStack(alignment: .leading, spacing: 2) {
                FittedTitle(title: repo.name)
                    .font(Metrics.Home.hostName)
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityIdentifier("repo-\(repo.name)")
                standing
            }
            Spacer()
            Menu {
                menu
            } label: {
                Image(systemName: "ellipsis")
                    .font(Metrics.Home.hostMore)
                    .foregroundStyle(Palette.muted)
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

    /// Under its name, each host shown that holds it and isn't connected, its name and how it
    /// stands, as a host's header said it; and what asking it something last failed with.
    private var standing: some View {
        ForEach(repo.hosts) { host in
            if let standing = Words.beside(host) {
                HStack(spacing: 4) {
                    Text(host.name)
                    Standing(words: standing, working: host.state == .reconnecting)
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(Words.named(host))
            }
            if let failure = failures[host.key] {
                Text(failure)
            }
        }
        .font(.footnote)
        .foregroundStyle(Palette.muted)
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
