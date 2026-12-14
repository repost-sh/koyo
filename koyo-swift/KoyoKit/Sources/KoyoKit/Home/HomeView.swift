import SwiftUI

/// The pool's sessions by host (`Directory`): each host, its worktrees with chats or terminals
/// open, and a card of those in each, leading to their screens. Floating at the bottom
/// (`HomeBar`): Settings on the left; search and the filter, then the overview, on the right. Every connected
/// host's projects, chats and terminals are followed while the app is in front, asked for again
/// as a host's state changes and as the app comes back; a host that can't be reached keeps what
/// it listed last, its header saying how it stands.
struct HomeView: View {
    let phone: Phone
    let scanner: any CodeScanner
    @State private var navigator: Navigator
    @State private var query = ""
    @State private var searching = false
    @State private var shown = Directory.Shown.all
    @State private var folded: Set<String> = []
    @State private var failures: [DeviceKey: PhoneFailure] = [:]
    /// Why a deleted worktree's branch stayed, when it was to go and couldn't, until it's read.
    @State private var branchKept: String?
    @Environment(\.scenePhase) private var scenePhase

    init(phone: Phone, scanner: any CodeScanner) {
        self.phone = phone
        self.scanner = scanner
        _navigator = State(initialValue: Navigator(phone: phone))
    }

    var body: some View {
        NavigationStack(path: $navigator.path) {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: Metrics.Home.hostSpacing) {
                    ForEach(Directory(phone, shown: shown, query: query).hosts) { host in
                        HostSection(
                            host: host,
                            projects: phone.projects,
                            failure: failures[host.id].map { Words.failed($0, host: host.device) },
                            folded: $folded
                        ) { failed in failures[host.id] = failed }
                    }
                }
                .padding(.horizontal, Metrics.Home.side)
                .padding(.top, Metrics.Home.top)
                .padding(.bottom, 24)
            }
            .scrollEdgeEffectHidden(true, for: .all)
            .background(Palette.canvas)
            .toolbarVisibility(.hidden, for: .navigationBar)
            .safeAreaInset(edge: .bottom, spacing: 0) {
                HomeBar(query: $query, searching: $searching, shown: $shown)
            }
            .navigationDestination(for: Route.self) { route in
                Group {
                    switch route {
                    case .chat(let host, let chat):
                        ChatView(phone: phone, host: host, chat: chat)
                    case .terminal(let host, let record):
                        TabSpace(phone: phone, scanner: scanner, entry: .page(host, record))
                    case .overview:
                        TabSpace(phone: phone, scanner: scanner, entry: .overview)
                    }
                }
                .id(route)
            }
        }
        .onChange(of: phone.projects) { _, projects in
            Task {
                if let opened = await navigator.listed(projects) {
                    failures[opened.host] = opened.failure
                }
            }
        }
        .sheet(item: $navigator.worktree) { sheet in
            Group {
                switch sheet {
                case .new(let ask):
                    NewWorktreeSheet(ask: ask) { made, failed in failures[made.host] = failed }
                case .delete(let ask):
                    DeleteWorktreeSheet(ask: ask) { kept in branchKept = kept }
                }
            }
            .environment(navigator)
        }
        .alert(
            Words.branchStayed,
            isPresented: Binding(get: { branchKept != nil }, set: { if !$0 { branchKept = nil } })
        ) {
        } message: {
            Text(branchKept ?? "")
        }
        .environment(navigator)
        .task(id: Following(states: phone.hosts.map(\.state), phase: scenePhase)) {
            guard scenePhase == .active else { return }
            for host in phone.hosts where host.state == .connected {
                failures[host.key] = await follow(host.key)
            }
        }
        .sheet(isPresented: $navigator.settings) {
            SettingsView(phone: phone, scanner: scanner)
        }
    }

    /// Follows `host`'s projects, chats and terminals from now on. The first failure, if one
    /// failed.
    private func follow(_ host: DeviceKey) async -> PhoneFailure? {
        if let failed = await phone.followProjects(on: host) { return failed }
        if let failed = await phone.watchThreads(on: host) { return failed }
        return await phone.followTerminals(on: host)
    }

    /// What the hosts' lists are followed again for: a host's state changing, the app coming
    /// back.
    private struct Following: Equatable {
        let states: [DeviceState]
        let phase: ScenePhase
    }
}
