import Foundation
import KoyoWire
import Observation
import os

/// The phone as its screens see it (`docs/remote.md` 11): the core started with the key the
/// Keychain keeps, its state as the core last said, the pool's projects as one list, each host's
/// chats and terminals followed, each worktree's layout and each Mac's branch prefix, look and
/// spaces followed, and where each open chat's and attached terminal's updates go.
/// Out of the pool, removed or having left, it forgets its key and its folder and starts again
/// under a new key, alone, so it can join anew.
@MainActor
@Observable
public final class Phone {
    /// What the core last said of the phone; nil until it first says.
    package private(set) var state: PhoneState?
    /// Why the core couldn't start, when it couldn't.
    package private(set) var failure: String?
    /// The pool's projects, each with its worktrees on every host, as the core last said once a
    /// host's were followed: what a host that can't be reached listed last stays.
    package private(set) var projects: [Project] = []
    /// Each host's chats, as the core last said, once watched.
    package internal(set) var threads: [DeviceKey: [ThreadSummary]] = [:]
    /// Each host's terminals, as the core last said, once followed: each one's record and the
    /// last line of its screen.
    package private(set) var terminalLists: [DeviceKey: [TerminalSummary]] = [:]
    /// The last screen each terminal showed on this phone while attached, which its page draws
    /// first as it opens again, each terminal's held apart (`Screens`).
    package private(set) var screens = Screens()
    /// Each worktree's layout followed, as the core last said: the Mac's tabs; none while it has
    /// none, when the worktree's sessions stand alone.
    package private(set) var layouts: [LayoutKey: MacLayout] = [:]
    /// What each followed worktree's Mac tabs show, in order, which the home lists its sessions
    /// by: unlike its layout, unchanged by a pane's title or focus.
    package private(set) var tabOrders: [LayoutKey: [PaneWith]] = [:]
    /// What each checkout followed has changed and how its branch stands, as the core last said.
    package private(set) var checkouts: [LayoutKey: Checkout] = [:]
    /// What new branches go under on each Mac followed, as the core last said; none while its
    /// app can't be reached, when New Worktree takes the default.
    package private(set) var branchPrefixes: [DeviceKey: BranchPrefix] = [:]
    /// Each Mac followed's colour theme, as the core last said it, kept while its app can't be
    /// reached, as the core keeps drawing its terminals in it.
    package private(set) var looks: [DeviceKey: MacTheme] = [:]
    /// The colour themes each Mac followed picked, as its settings last said, kept while its app
    /// can't be reached.
    package private(set) var pickedThemes: [DeviceKey: PickedThemes] = [:]
    /// Koyo's own theme, the core's, which the screens draw in until a Mac's comes.
    package private(set) var ownTheme: MacTheme?
    /// The spaces of each Mac followed, as the core last said; none while its app can't be
    /// reached.
    package private(set) var sidebars: [DeviceKey: MacSidebar] = [:]
    /// The devices that joined (10.1), which the phone says once each while it's open, one at a
    /// time, each for a few seconds. The first is said now; the others wait their turn.
    private(set) var arrivals: [Device] = []

    /// The device that joined the phone says now, if any.
    package var arrival: Device? { arrivals.first }

    /// How much of what an agent did along the way each chat shows, the Mac's verbosity of
    /// that name: told the core as it starts, and again each time it's set.
    @ObservationIgnored package var verbosity = VerbosityPreset.normal {
        didSet {
            guard verbosity != oldValue else { return }
            tellVerbosity()
        }
    }

    /// Whether the phone shows the dark appearance: told the core as it starts and each time it
    /// changes, as the Macs' terminals are drawn in their themes for it.
    package var dark = true {
        didSet {
            guard dark != oldValue else { return }
            tellAppearance()
        }
    }

    @ObservationIgnored private var core: PhoneCore?
    @ObservationIgnored private let folder: URL
    @ObservationIgnored private let name: String
    @ObservationIgnored private let release: String
    @ObservationIgnored private let commit: String
    /// A wait of the given length from now, by the phone's clock, for a pause in the typing.
    @ObservationIgnored private let pause: @Sendable (Duration) -> @Sendable () async throws -> Void
    @ObservationIgnored var chats: [ChatKey: Weak<ChatSession>] = [:]
    @ObservationIgnored let chatCache = ChatCache()
    @ObservationIgnored let chatDiskCache: ChatDiskCache
    @ObservationIgnored private var terminals: [TerminalKey: Weak<TerminalSession>] = [:]
    private typealias ActTask = Task<Result<Answer, PhoneFailure>?, Never>

    private struct ActSlot: Hashable {
        let key: TerminalKey
        let local: Bool
    }

    /// The act asked last of each terminal per lane (network vs local VT), which the next waits
    /// for so each lane reaches the core in order without blocking local selection on network RPCs.
    @ObservationIgnored private var acting: [ActSlot: ActTask] = [:]
    /// How many split tabs keep each terminal, which the core watches while one does.
    @ObservationIgnored private var watchers: [TerminalKey: Int] = [:]
    @ObservationIgnored private var resetting = false
    /// The pool as the last member state listed it, which the next is compared with; nil before
    /// the first, and while this phone is in no pool.
    @ObservationIgnored private var known: PoolListing?
    @ObservationIgnored private var noticing: Task<Void, Never>?
    /// What's written in each chat's composer and not sent yet, read from the folder as the
    /// phone starts.
    @ObservationIgnored private var drafts: [String: Draft] = [:]
    /// The writing of the drafts changed since the folder last had them, which waits for a pause
    /// in the typing; nil while the folder has them as they are.
    @ObservationIgnored private var pausing: Task<Void, Never>?
    /// The drafts written last, which the next waits for: they reach the folder in order.
    @ObservationIgnored private var keeping: Task<Void, Never>?
    /// What a swipe between a tab's panes holds back while it runs; nil while every update is
    /// taken as it comes.
    @ObservationIgnored var held: HeldUpdates?

    /// A phone keeping its state in `folder`, called `name` on every device, of the build of Koyo
    /// `release` made from `commit`: the core's in a folder of its own there, and the chats'
    /// drafts beside it, written once `clock` says the typing paused.
    public init<C: Clock<Duration>>(
        folder: URL,
        name: String,
        release: String,
        commit: String,
        clock: C
    ) {
        self.folder = folder
        chatDiskCache = ChatDiskCache(folder: folder)
        drafts = Draft.read(in: folder)
        self.name = name
        self.release = release
        self.commit = commit
        pause = { duration in
            let deadline = clock.now.advanced(by: duration)
            return { try await clock.sleep(until: deadline, tolerance: nil) }
        }
    }

    /// Starts the core with the key the Keychain keeps, made now on first launch.
    package func start() {
        do {
            let seed = try Seed.current()
            core = try PhoneCore(
                seed: seed,
                folder: folder.appending(path: "core"),
                name: name,
                release: release,
                commit: commit
            ) { [weak self] delivery in
                self?.take(delivery)
            }
            ownTheme = try PhoneCore.ownTheme()
            failure = nil
            tellVerbosity()
            tellAppearance()
        } catch {
            failure = String(describing: error)
        }
    }

    /// What asking the core `request` came to, off the main thread: its answer or its failure;
    /// nil when no core ran to ask, as while this phone starts again under a new key, which is
    /// nothing a screen shows.
    package func ask(_ request: PhoneRequest) async -> Result<Answer, PhoneFailure>? {
        guard let core else { return nil }
        return await core.request(request)
    }

    /// Asks the core `request` and hands `use` its answer: its failure, if it failed; nil once it
    /// was answered, and when no core ran to ask.
    package func perform(
        _ request: PhoneRequest,
        then use: (Answer) async -> Void = { _ in }
    ) async -> PhoneFailure? {
        switch await ask(request) {
        case .success(let answer):
            await use(answer)
            return nil
        case .failure(let failure):
            return failure
        case nil:
            return nil
        }
    }

    /// What's written in `chat`'s composer and not sent, as it was left.
    func draft(for chat: ChatKey) -> Draft {
        drafts[chat.kept] ?? Draft()
    }

    /// Keeps `draft` as what's written in `chat`'s composer, there again when the chat next
    /// opens, after a restart too, as the Mac keeps a chat's draft, a chat closed on another
    /// device included; an empty one is forgotten. The folder has it once the typing pauses for
    /// `draftPause` from now, by the phone's clock, so what's typed is written once rather than
    /// at every key, or at once when the drafts are written (`writeDrafts`). The writing that
    /// waits for the pause, done once it's in the folder.
    @discardableResult
    func keep(_ draft: Draft, for chat: ChatKey) -> Task<Void, Never>? {
        guard drafts[chat.kept] ?? Draft() != draft else { return pausing }
        drafts[chat.kept] = draft.isEmpty ? nil : draft
        pausing?.cancel()
        let typingPaused = pause(Self.draftPause)
        pausing = Task { [weak self] in
            guard (try? await typingPaused()) != nil else { return }
            await self?.writeDrafts()?.value
        }
        return pausing
    }

    /// Gives the drafts changed since the folder last had them to the folder now, without
    /// waiting for a pause in the typing: as the app leaves the screen, or a composer does. The
    /// writing, which reaches the folder after every one before it; nil when none was ever
    /// needed.
    @discardableResult
    package func writeDrafts() -> Task<Void, Never>? {
        guard let waiting = pausing else { return keeping }
        waiting.cancel()
        pausing = nil
        let folder = folder
        let drafts = drafts
        let previous = keeping
        keeping = Task.detached {
            await previous?.value
            Draft.write(drafts, to: folder)
        }
        return keeping
    }

    /// How long the drafts wait after they last changed before they're written: a pause in the
    /// typing.
    package static let draftPause = Duration.milliseconds(500)

    private static let chatsLog = Diagnostics.logger("chats")

    /// Tells the core how much of what an agent did each chat shows: it lays out each chat open
    /// again. A core that didn't start is told as it starts.
    private func tellVerbosity() {
        guard core != nil else { return }
        let preset = verbosity
        Task {
            if case .failure(let failed)? = await ask(.chatVerbosity(preset: preset)) {
                Self.chatsLog.warning(
                    "how much of a chat shows: \(failed.says, privacy: .public)"
                )
            }
        }
    }

    /// Follows `host`'s terminals: as they are now, then as the core says they change. Its failure,
    /// if it failed.
    package func followTerminals(on host: DeviceKey) async -> PhoneFailure? {
        await perform(.terminals(host: host)) { answer in
            if case .terminals(let listed) = answer { terminalLists[host] = listed }
        }
    }

    func register(_ session: TerminalSession) {
        terminals[session.key] = Weak(session)
    }

    /// Asks the core `act` of the terminal `key` once every prior act in the same lane (local VT
    /// or network) is answered: what it came to, nil when no core ran to ask.
    @discardableResult
    package func act(
        _ act: TerminalAct,
        on key: TerminalKey
    ) -> Task<Result<Answer, PhoneFailure>?, Never> {
        let slot = ActSlot(key: key, local: act.isLocal)
        let previous = acting[slot]
        let request = PhoneRequest.terminal(host: key.host, terminal: key.terminal, act: act)
        let asked = Task {
            _ = await previous?.value
            return await ask(request)
        }
        acting[slot] = asked
        return asked
    }

    /// A split tab keeps the terminal `key` in a pane: the core watches it, its screens coming to
    /// `screens`, while any tab does.
    package func watch(_ key: TerminalKey) {
        let count = watchers[key, default: 0] + 1
        watchers[key] = count
        if count == 1 { act(.watch, on: key) }
    }

    /// A split tab keeping the terminal `key` let it go: the core watches it no more once none
    /// does.
    package func unwatch(_ key: TerminalKey) {
        let count = watchers[key, default: 0] - 1
        watchers[key] = count > 0 ? count : nil
        if count == 0 { act(.unwatch, on: key) }
    }

    /// Keeps `key` watched as its own page opens only when a split tab is already watching it,
    /// avoiding a tear-down and re-attach without issuing an extra watch RPC when opening cold.
    package func retainWatch(ifWatching key: TerminalKey) -> Bool {
        guard let count = watchers[key], count > 0 else { return false }
        watchers[key] = count + 1
        return true
    }

    /// Returns a cancellable sleep closure for `duration` using the phone's clock.
    func wait(for duration: Duration) -> @Sendable () async throws -> Void {
        pause(duration)
    }

    /// Holds streaming frame, chat, and list updates while a swipe between a tab's panes runs so
    /// it slides uninterrupted. Calls nest and flush once every caller releases via
    /// `letUpdatesGo`.
    package func holdUpdates() {
        if let held {
            held.depth += 1
        } else {
            held = HeldUpdates()
        }
    }

    /// Releases one swipe's hold; once no swipe holds updates, flushes every held list, frame,
    /// and chat update in order.
    package func letUpdatesGo() {
        guard let hold = held else { return }
        hold.depth -= 1
        guard hold.depth == 0 else { return }
        held = nil
        if let projects = hold.projects { self.projects = projects }
        for (host, listed) in hold.threads { applyThreads(listed, on: host) }
        for (host, listed) in hold.terminalLists { applyTerminals(listed, on: host) }
        for (key, layout) in hold.layouts { take(layout, for: key) }
        for frame in hold.screens.values {
            keepScreen(frame)
            terminals[frame.key]?.value?.show(frame)
        }
        for (key, chat) in hold.chats {
            if let session = chats[key]?.value {
                chat.show(in: session)
                if chat.view != nil {
                    chatCache.markWarmed(key, updatedAt: updatedAt(of: key))
                    chatCache.notifyWarmed([session])
                }
            }
        }
    }

    /// Applies `host`'s newest terminal list and forgets cached screens of removed terminals.
    private func applyTerminals(_ listed: [TerminalSummary], on host: DeviceKey) {
        terminalLists[host] = listed
        guard screens.hasAny(on: host) else { return }
        let kept = Set(listed.map { TerminalKey(host: host, terminal: $0.record.handle) })
        let gone = screens.held(on: host, besides: kept)
        if !gone.isEmpty { screens.forget(gone) }
    }

    /// Keeps `frame` as its terminal's last screen: in the place it holds, which redraws what
    /// reads that terminal alone, or, its first, in a place of its own.
    private func keepScreen(_ frame: TerminalFrame) {
        if let last = screens.holder(of: frame.key) {
            last.frame = frame
        } else {
            screens.hold(frame)
        }
    }

    private func holdOrApply(_ hold: (HeldUpdates) -> Void, apply: () -> Void) {
        if let held {
            hold(held)
        } else {
            apply()
        }
    }

    func take(_ delivery: Delivery) {
        switch delivery {
        case .update(.state(let state)):
            self.state = state
            let listing = PoolListing(state)
            if let listing { say(listing.joined(since: known)) }
            known = listing
            if state == .removed { forgetAndStartAgain() }
        case .update(.projects(let listed)):
            holdOrApply({ $0.hold(listed) }, apply: { projects = listed })
        case .update(.threads(let host, let listed)):
            holdOrApply(
                { $0.hold(threads: listed, on: host) },
                apply: { applyThreads(listed, on: host) }
            )
        case .update(.terminals(let host, let listed)):
            holdOrApply(
                { $0.hold(terminals: listed, on: host) },
                apply: { applyTerminals(listed, on: host) }
            )
        case .update(.thread(let host, let view)):
            takeThread(view, on: host, raw: nil)
        case .thread(let host, let view, let raw):
            takeThread(view, on: host, raw: raw)
        case .update(.threadAppended(let grown)):
            let key = ChatKey(host: grown.host, thread: grown.thread)
            holdOrApply({ $0.hold(grown, of: key) }, apply: { chats[key]?.value?.append(grown) })
        case .update(.terminalLink(let host, let terminal, let attached)):
            terminals[TerminalKey(host: host, terminal: terminal)]?.value?.link(attached)
        case .update(.terminalClosed(let host, let terminal)):
            let key = TerminalKey(host: host, terminal: terminal)
            if screens[key] != nil { screens.forget([key]) }
            held?.forget(key)
            acting[ActSlot(key: key, local: false)] = nil
            acting[ActSlot(key: key, local: true)] = nil
            terminals[key]?.value?.end()
        case .update(.layout(let host, let worktree, let layout)):
            let key = LayoutKey(host: host, worktree: worktree)
            holdOrApply({ $0.hold(layout, for: key) }, apply: { take(layout, for: key) })
        case .update(.checkout(let host, let worktree, let checkout)):
            checkouts[LayoutKey(host: host, worktree: worktree)] = checkout
        case .update(.settings(let host, let prefix, let themes)):
            branchPrefixes[host] = prefix
            if let themes { pickedThemes[host] = themes }
        case .update(.look(let host, let look?)):
            looks[host] = look
        case .update(.look(_, nil)):
            break
        case .update(.sidebar(let host, let sidebar)):
            sidebars[host] = sidebar
        case .frames(let frames):
            holdOrApply(
                { held in
                    for frame in frames { held.hold(frame) }
                },
                apply: {
                    for frame in frames {
                        keepScreen(frame)
                        terminals[frame.key]?.value?.show(frame)
                    }
                }
            )
        }
    }

    /// Takes in `layout` as the worktree `key`'s, and what its tabs show where that changed.
    private func take(_ layout: MacLayout?, for key: LayoutKey) {
        layouts[key] = layout
        let shows = layout?.shows
        if tabOrders[key] != shows { tabOrders[key] = shows }
    }

    /// Says each device of `arrived` joined in turn, after those waiting, each for a few seconds.
    private func say(_ arrived: [Device]) {
        arrivals += arrived
        guard noticing == nil, !arrivals.isEmpty else { return }
        noticing = Task { [weak self] in
            while true {
                try? await Task.sleep(for: .seconds(5))
                guard let self else { return }
                arrivals.removeFirst()
                if arrivals.isEmpty {
                    noticing = nil
                    return
                }
            }
        }
    }

    /// This phone is out of the pool, removed or having left: its key is never used again, so it
    /// forgets the key and what it kept, and starts again under a new one, to join anew.
    private func forgetAndStartAgain() {
        guard !resetting, let stopping = core else { return }
        resetting = true
        core = nil
        projects = []
        threads = [:]
        terminalLists = [:]
        screens = Screens()
        held = nil
        chats = [:]
        chatCache.clear()
        chatDiskCache.clear()
        terminals = [:]
        acting = [:]
        watchers = [:]
        drafts = [:]
        pausing?.cancel()
        pausing = nil
        let writing = keeping
        Task {
            await stopping.stop()
            await writing?.value
            do {
                if FileManager.default.fileExists(atPath: folder.path) {
                    try FileManager.default.removeItem(at: folder)
                }
                try Seed.forget()
                start()
            } catch {
                failure = String(describing: error)
            }
            resetting = false
        }
    }
}
