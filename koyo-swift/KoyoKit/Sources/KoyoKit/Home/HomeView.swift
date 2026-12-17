import KoyoPhone
import KoyoWire
import SwiftUI

/// The pool's sessions by repository (`Directory`), as a list or as the overview, as the eye last
/// left it, remembered. The overview is the zoom space's (`TabSpace`), the one place sessions open
/// up close, from a card or from the list, and it's where pinching out of one lands. The list:
/// each repository, its worktrees with chats or terminals open on every host, each worktree's name
/// beside its host's badge, and a card of its sessions; it gives way while a session shows up
/// close. List and overview head a repository and a worktree with the same views at the same
/// place under the status bar, iOS's navigation bar showing for neither, so the eye moves nothing
/// there. Floating at the bottom of either, the bar (`HomeBar`): Settings on the left; search and
/// the filter, which keeps a kind of session and the host shown, then the eye, on the right. Every
/// connected host's projects, chats and terminals are followed while the app is in front, asked
/// for again as a host's state changes and as the app comes back; a host that can't be reached
/// keeps what it listed last, its repositories saying how it stands. The layout of each worktree
/// with sessions open is followed from the Mac where its project lives (`LayoutFollowing`). What's
/// drawn moves on its own only while the app is in front.
struct HomeView: View {
    let phone: Phone
    @State private var navigator: Navigator
    @State private var space: Space
    @State private var failures: [DeviceKey: PhoneFailure] = [:]
    /// Why a deleted worktree's branch stayed, when it was to go and couldn't, until it's read.
    @State private var branchKept: String?
    @AppStorage(Preferences.homeDisplay) private var display: HomeDisplay
    @Environment(\.scenePhase) private var scenePhase

    init(phone: Phone) {
        self.phone = phone
        let navigator = Navigator(phone: phone)
        _navigator = State(initialValue: navigator)
        _space = State(initialValue: Space(phone: phone, navigator: navigator))
    }

    var body: some View {
        NavigationStack {
            let listed = display == .list && !navigator.upClose
            ZStack {
                TabSpace(space: space, covered: listed, failures: worded) { host, failed in
                    failures[host] = failed
                }
                if listed {
                    list
                }
            }
        }
        .background {
            GeometryReader { window in
                Color.clear
                    .onAppear { space.status = window.safeAreaInsets.top }
                    .onChange(of: window.safeAreaInsets.top) { _, now in space.status = now }
            }
        }
        .environment(\.liveAnimations, scenePhase == .active)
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
            isPresented: Binding(isPresent: $branchKept)
        ) {
        } message: {
            Text(branchKept ?? "")
        }
        .joinSheet(isPresented: $navigator.joining)
        .environment(navigator)
        .task(id: Following(states: phone.hosts.map(\.state), phase: scenePhase)) {
            guard scenePhase == .active else { return }
            for host in phone.hosts where host.state == .connected {
                failures[host.key] = await follow(host.key)
            }
        }
        .followingLayouts(of: phone)
        .sheet(isPresented: $navigator.settings) {
            SettingsView()
        }
        .onChange(of: display) { _, _ in
            navigator.dismissSearch()
        }
    }

    /// The list: each repository the home keeps, and the bar under it; its rows go under the
    /// status bar's soft edge as the overview's cards do, its top laid out as the overview's.
    private var list: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: Metrics.Home.hostSpacing) {
                ForEach(space.directory.repos) { repo in
                    RepoSection(repo: repo, failures: worded) { host, failed in
                        failures[host] = failed
                    }
                }
            }
            .padding(.horizontal, Metrics.Home.side)
            .padding(.top, Metrics.Home.top)
            .padding(.bottom, 24)
        }
        .scrollDismissesKeyboard(.interactively)
        .safeAreaInset(edge: .top, spacing: 0) {
            Color.clear.frame(height: space.status)
        }
        .ignoresSafeArea(.container, edges: .top)
        .scrollEdgeEffectHidden(true, for: .top)
        .scrollEdgeEffectStyle(.soft, for: .bottom)
        .overlay {
            SystemBarBlur()
                .ignoresSafeArea()
        }
        .background(Palette.canvas)
        .contentShape(.rect)
        .simultaneousGesture(
            TapGesture().onEnded { navigator.blurSearch() },
            isEnabled: navigator.searching
        )
        .safeAreaBar(edge: .bottom, spacing: 0) {
            HomeBar(display: $display)
        }
    }

    /// What asking each host something last failed with, in the phone's words.
    private var worded: [DeviceKey: String] {
        Dictionary(
            uniqueKeysWithValues: failures.map { host, failure in
                (host, Words.failed(failure, host: phone.device(host)))
            }
        )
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
