import KoyoPhone
import KoyoWire
import SwiftUI

/// The pool's sessions by repository (`Directory`), as a list (`HomeList`): a page for each space
/// of a Mac's sidebar, swiped between, each repository of the space in the Mac's order, its
/// worktrees with chats or terminals open on every host, each worktree's name beside its host's
/// badge, and a card of its sessions; a tap on a repository's or a worktree's name folds what's
/// under it away. A session opens from its row on its own screen (`SessionScreen`), pushed on the
/// navigation stack over the list, which iOS's navigation bar heads, its back button and a swipe
/// from the edge going back to the list; the list has no bar. Floating at the bottom of the list,
/// the bar (`HomeBar`): Settings on the left; search and the filter, which keeps a kind of session
/// and the host shown, on the right. Every connected host's projects, chats and terminals, and
/// each Mac's spaces, are followed while the app is in front, asked for again as a host's state
/// changes and as the app comes back; a host that can't be reached keeps what it listed last, its
/// repositories saying how it stands. The layout of each worktree with sessions open is followed
/// from the Mac where its project lives (`LayoutFollowing`). What's drawn moves on its own only
/// while the app is in front.
struct HomeView: View {
    let phone: Phone
    @State private var navigator: Navigator
    @State private var failures: [DeviceKey: PhoneFailure] = [:]
    /// Why a deleted worktree's branch stayed, when it was to go and couldn't, until it's read.
    @State private var branchKept: String?
    /// The status bar's bottom, the window's width and the room it keeps clear at its bottom.
    @State private var status: CGFloat = 0
    @State private var screenWidth: CGFloat = 0
    @State private var bottomInset: CGFloat = 0
    @Environment(\.scenePhase) private var scenePhase

    init(phone: Phone) {
        self.phone = phone
        _navigator = State(initialValue: Navigator(phone: phone))
    }

    var body: some View {
        let following = Following(connected: connectedHosts, phase: scenePhase)
        let preloadingActive = scenePhase == .active && navigator.stack.isEmpty
        navigation
            .background { windowMetrics }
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
            .themed(phone.theme(near: navigator.host))
    }

    private var navigation: some View {
        NavigationStack(path: $navigator.stack) {
            HomeList(status: status, failures: worded) { host, failed in
                failures[host] = failed
            }
            .navigationDestination(for: Route.self) { route in
                SessionScreen(
                    route: route,
                    status: status,
                    screenWidth: screenWidth,
                    initialBottom: bottomInset
                )
            }
        }
    }

    private var windowMetrics: some View {
        GeometryReader { window in
            Color.clear
                .onChange(of: window.safeAreaInsets.top, initial: true) { _, now in
                    if status != now { status = now }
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
    /// blocks the others, and a Mac's spaces and theme, which stand behind while its app can't be
    /// reached.
    /// The first failure of the three, if any failed.
    private func follow(_ host: DeviceKey) async -> PhoneFailure? {
        async let projects = phone.followProjects(on: host)
        async let threads = phone.watchThreads(on: host)
        async let terminals = phone.followTerminals(on: host)
        async let spaces: Void = followSpaces(of: host)
        let (projectsFailure, threadsFailure, terminalsFailure, _) = await (
            projects, threads, terminals, spaces
        )
        return projectsFailure ?? threadsFailure ?? terminalsFailure
    }

    /// Follows the spaces of `host`, its colour theme and its settings, the themes it picked
    /// among them, when it's a Mac.
    private func followSpaces(of host: DeviceKey) async {
        guard phone.device(host)?.system == .macOS else { return }
        async let sidebar = phone.followSidebar(on: host)
        async let look = phone.followLook(on: host)
        async let settings = phone.followSettings(on: host)
        _ = await (sidebar, look, settings)
    }

    /// Open chats in top-to-bottom visual order as shown in the Home directory so the chats right
    /// under the user's thumb warm first.
    private var visibleChatOrder: [ChatKey] {
        navigator.directory.repos.flatMap { repo in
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

    /// What drives background chat preloading while the app is active on Home (paused while a
    /// session's screen shows so taps never contend with background warming).
    private struct Preloading: Equatable {
        let active: Bool
        let connected: Set<DeviceKey>
        let stamps: [ChatKey: String]
    }
}
