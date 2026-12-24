import KoyoPhone
import KoyoWire
import SwiftUI

/// The home as the core makes it, narrowed by its filter (`Directory`), as a
/// list (`HomeList`): a page for each space of a Mac's sidebar, swiped between, each repository of
/// the space in the Mac's order, its worktrees with chats or terminals open on every host, each
/// worktree's name beside its host's badge, and a card of its sessions; a tap on a repository's or
/// a worktree's name folds what's under it away. A session opens from its row on its own screen (`SessionScreen`), pushed on the
/// navigation stack over the list, which iOS's navigation bar heads, its back button and a swipe
/// from the edge going back to the list; the list has no bar. Floating at the bottom of the list,
/// the bar (`HomeBar`): Settings on the left, the accounts on the right. The filter, which keeps a
/// kind of session and the host shown, stands beside a page's name (`HomeFilter`). What the home
/// is made of on every connected host, its projects, chats, terminals and a Mac's spaces, is
/// followed while the app is in front, asked for again of every host as the app comes back and of
/// a host as it connects, and the core hands the home on whole once it all answered; until it
/// comes again, the home it handed last is drawn. A host that can't
/// be reached keeps what it listed last, its repositories saying how it stands, and once none can, or
/// a session's own can't, a pill says why (`ConnectionPill`). What's drawn moves
/// on its own only while the app is in front.
struct HomeView: View {
    let phone: Phone
    @State private var navigator: Navigator
    @State private var failures: [DeviceKey: PhoneFailure] = [:]
    /// The connected hosts followed since the app came to the front; none while it isn't there.
    @State private var followed: Set<DeviceKey> = []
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
            .environment(\.windowRoom, WindowRoom(width: screenWidth, indicator: bottomInset))
            .onChange(of: phone.worktrees) { _, worktrees in
                Task {
                    if let opened = await navigator.listed(worktrees) {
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
                let connected = following.phase == .active ? following.connected : []
                let new = connected.subtracting(followed)
                followed = connected
                await withTaskGroup(of: (DeviceKey, PhoneFailure?).self) { group in
                    for host in new {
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
            .sheet(isPresented: $navigator.settings) {
                SettingsView()
            }
            .themed(phone.theme(near: navigator.host))
    }

    /// The list and the sessions pushed over it; and, over whichever shows, the question a close
    /// of a Mac's pane or tab refused for the chats at work it stops asks, from a session's menu
    /// or a tab's row.
    private var navigation: some View {
        @Bindable var panes = navigator.panes
        return NavigationStack(path: $navigator.stack) {
            HomeList(status: status, screenWidth: screenWidth, failures: worded) { host, failed in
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
        .closeConfirmation(
            about: $panes.closing,
            asked: { closing in
                switch closing.loses {
                case .terminals(let ending): Words.closeTerminals(ending)
                case .chats(let chats): Words.closeChatsAtWork(chats)
                }
            },
            close: { closing in
                Task {
                    await panes.close(
                        closing.pane,
                        of: closing.tab,
                        whole: closing.whole,
                        agreed: closing.loses
                    )
                }
            }
        )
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

    /// What asking each host something last failed with, in the phone's words; not for one out of
    /// reach, which says how it stands.
    private var worded: [DeviceKey: String] {
        Dictionary(
            uniqueKeysWithValues: failures.compactMap { key, failure in
                let host = phone.device(key)
                guard host.flatMap({ phone.unreached([$0]) }) == nil else { return nil }
                return (key, Words.failed(failure, host: host))
            }
        )
    }

    /// The keys of hosts currently connected, computed directly from the pool state without
    /// sorting so offline/reconnecting churn on unrelated hosts never restarts active follows.
    private var connectedHosts: Set<DeviceKey> {
        guard case .member(let devices, _) = phone.state else { return [] }
        return Set(devices.lazy.filter { $0.address != nil && $0.state == .connected }.map(\.key))
    }

    /// Follows what the home is made of on `host`, which the core follows part by part so one
    /// unavailable service never blocks the others, and a Mac's theme, settings and accounts,
    /// which stand behind while its app can't be reached. The home's failure, if it failed.
    private func follow(_ host: DeviceKey) async -> PhoneFailure? {
        async let home = phone.followHome(on: host)
        async let mac: Void = followMac(host)
        let (failure, _) = await (home, mac)
        return failure
    }

    /// Follows the colour theme of `host`, its settings, the themes it picked among them, and its
    /// accounts, when it's a Mac.
    private func followMac(_ host: DeviceKey) async {
        guard phone.device(host)?.system == .macOS else { return }
        async let look = phone.followLook(on: host)
        async let settings = phone.followSettings(on: host)
        async let accounts = phone.followAccounts(on: host)
        _ = await (look, settings, accounts)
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

    /// Open chat recency stamps across `hosts`, triggering background preloading when the home
    /// lists a chat or an open chat changes on a host.
    private func preloadStamps(on hosts: Set<DeviceKey>) -> [ChatKey: String] {
        var stamps: [ChatKey: String] = [:]
        for (host, threads) in phone.sessions.openChats where hosts.contains(host) {
            for thread in threads {
                stamps[ChatKey(host: host, thread: thread.id)] = thread.updatedAt ?? ""
            }
        }
        return stamps
    }

    /// What more hosts' lists are followed for: a host connecting, or the app coming back.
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
