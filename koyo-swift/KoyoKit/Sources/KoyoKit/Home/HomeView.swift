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
    @State private var screenWidth: CGFloat = 0
    @State private var bottomInset: CGFloat = 0
    @AppStorage(Preferences.homeDisplay) private var display: HomeDisplay
    @Environment(\.scenePhase) private var scenePhase

    init(phone: Phone) {
        self.phone = phone
        let navigator = Navigator(phone: phone)
        _navigator = State(initialValue: navigator)
        _space = State(initialValue: Space(phone: phone, navigator: navigator))
    }

    var body: some View {
        let following = Following(connected: connectedHosts, phase: scenePhase)
        let preloadingActive = scenePhase == .active && !navigator.inSession
        navigation
            .background { windowMetrics }
            .environment(\.liveAnimations, scenePhase == .active)
            .onChange(of: display, initial: true) { old, now in
                navigator.usesStack = now == .list
                if now == .overview, !navigator.stack.isEmpty {
                    navigator.stack.removeAll()
                }
                if old != now {
                    navigator.dismissSearch()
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
                isPresented: Binding(isPresent: $branchKept)
            ) {
            } message: {
                Text(branchKept ?? "")
            }
            .joinSheet(isPresented: $navigator.joining)
            .environment(navigator)
            .task(id: following) {
                guard following.phase == .active, !following.connected.isEmpty else { return }
                await withTaskGroup(of: (DeviceKey, PhoneFailure?).self) { group in
                    for host in following.connected {
                        group.addTask { (host, await follow(host)) }
                    }
                    for await (host, failed) in group {
                        failures[host] = failed
                    }
                }
            }
            .onChange(
                of: Preloading(
                    active: preloadingActive,
                    connected: preloadingActive ? following.connected : [],
                    stamps: preloadingActive ? preloadStamps(on: following.connected) : [:]
                ),
                initial: true
            ) { _, now in
                let preferred = now.active ? visibleChatOrder : []
                phone.syncPreload(
                    on: now.connected,
                    preferred: preferred,
                    paused: !now.active
                ) { texts in
                    MarkdownCache.shared.prewarm(texts)
                }
            }
            .followingLayouts(of: phone)
            .sheet(isPresented: $navigator.settings) {
                SettingsView()
            }
    }

    private var navigation: some View {
        NavigationStack(path: $navigator.stack) {
            Group {
                if display == .list {
                    HomeList(
                        space: space,
                        display: $display,
                        failures: worded
                    ) { host, failed in
                        failures[host] = failed
                    }
                } else {
                    TabSpace(space: space, covered: false, failures: worded) { host, failed in
                        failures[host] = failed
                    }
                }
            }
            .navigationDestination(for: Route.self) { route in
                SessionScreen(
                    route: route,
                    status: space.status,
                    screenWidth: screenWidth,
                    initialBottom: bottomInset,
                    onChoose: { chosen in
                        navigator.stack.removeAll()
                        display = .overview
                        space.choose(chosen)
                    },
                    onOverview: {
                        navigator.stack.removeAll()
                        display = .overview
                    }
                )
            }
        }
    }

    private var windowMetrics: some View {
        GeometryReader { window in
            Color.clear
                .onChange(of: window.safeAreaInsets.top, initial: true) { _, now in
                    if space.status != now { space.status = now }
                }
                .onChange(of: window.safeAreaInsets.bottom, initial: true) { _, now in
                    if bottomInset != now { bottomInset = now }
                }
                .onChange(of: window.size.width, initial: true) { _, width in
                    if width > 0, screenWidth != width { screenWidth = width }
                }
        }
        .ignoresSafeArea(.keyboard)
    }

    /// What asking each host something last failed with, in the phone's words.
    private var worded: [DeviceKey: String] {
        Dictionary(
            uniqueKeysWithValues: failures.map { host, failure in
                (host, Words.failed(failure, host: phone.device(host)))
            }
        )
    }

    /// The keys of hosts currently connected, computed directly from the pool state without
    /// sorting so offline/reconnecting churn on unrelated hosts never restarts active follows.
    private var connectedHosts: Set<DeviceKey> {
        guard case .member(let devices, _) = phone.state else { return [] }
        return Set(devices.lazy.filter { $0.address != nil && $0.state == .connected }.map(\.key))
    }

    /// Follows `host`'s projects, chats and terminals concurrently so one unavailable service never
    /// blocks the others. The first failure, if any failed.
    private func follow(_ host: DeviceKey) async -> PhoneFailure? {
        async let projects = phone.followProjects(on: host)
        async let threads = phone.watchThreads(on: host)
        async let terminals = phone.followTerminals(on: host)
        let (projectsFailure, threadsFailure, terminalsFailure) = await (
            projects, threads, terminals
        )
        return projectsFailure ?? threadsFailure ?? terminalsFailure
    }

    /// Open chats in top-to-bottom visual order as shown in the Home directory so the chats right
    /// under the user's thumb warm first.
    private var visibleChatOrder: [ChatKey] {
        space.directory.repos.flatMap { repo in
            repo.places.flatMap { place in
                place.sessions.compactMap(\.chatKey)
            }
        }
    }

    /// Open chat recency stamps across `hosts`, triggering background preloading when the thread
    /// list arrives or an open chat changes on a host.
    private func preloadStamps(on hosts: Set<DeviceKey>) -> [ChatKey: String] {
        var stamps: [ChatKey: String] = [:]
        for host in hosts {
            for thread in phone.threads[host] ?? [] where thread.tabOpen {
                stamps[ChatKey(host: host, thread: thread.id)] = thread.updatedAt ?? ""
            }
        }
        return stamps
    }

    /// What the hosts' lists are followed again for: the set of connected hosts changing, or the
    /// app coming back.
    private struct Following: Equatable {
        let connected: Set<DeviceKey>
        let phase: ScenePhase
    }

    /// What drives background chat preloading while the app is active on Home (paused while
    /// viewing a session up close so taps never contend with background warming).
    private struct Preloading: Equatable {
        let active: Bool
        let connected: Set<DeviceKey>
        let stamps: [ChatKey: String]
    }
}

/// The home's list of repositories and worktrees, kept in its own view so pushing onto
/// `Navigator.stack` never forces the list `ForEach` to re-evaluate on the tap frame.
private struct HomeList: View {
    let space: Space
    @Binding var display: HomeDisplay
    let failures: [DeviceKey: String]
    let made: (DeviceKey, PhoneFailure?) -> Void
    @Environment(Navigator.self) private var navigator

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: Metrics.Home.hostSpacing) {
                ForEach(space.directory.repos) { repo in
                    RepoSection(repo: repo, failures: failures, made: made)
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
        .toolbarVisibility(.hidden, for: .navigationBar)
    }
}
