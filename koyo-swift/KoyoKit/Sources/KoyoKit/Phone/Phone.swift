import Foundation
import Observation
import os

/// A chat open on a host.
public struct ChatKey: Hashable, Sendable {
    public let host: DeviceKey
    public let thread: String
}

/// A terminal attached on a host.
public struct TerminalKey: Hashable, Sendable {
    public let host: DeviceKey
    public let terminal: String
}

/// The phone as its screens see it (`docs/remote.md` 11): the core started with the key the
/// Keychain keeps, its state as the core last said, the pool's projects as one list, each host's
/// chats and terminals followed, and where each open chat's and attached terminal's updates go.
/// Out of the pool, removed or having left, it forgets its key and its folder and starts again
/// under a new key, alone, so it can join anew.
@MainActor
@Observable
public final class Phone {
    /// What the core last said of the phone; nil until it first says.
    public private(set) var state: PhoneState?
    /// Why the core couldn't start, when it couldn't.
    public private(set) var failure: String?
    /// The pool's projects, each with its worktrees on every host, as the core last said once a
    /// host's were followed: what a host that can't be reached listed last stays.
    public private(set) var projects: [Project] = []
    /// Each host's chats, as the core last said, once watched.
    public private(set) var threads: [DeviceKey: [ThreadSummary]] = [:]
    /// Each host's terminals, as the core last said, once followed: each one's record and the
    /// last line of its screen.
    public private(set) var terminalLists: [DeviceKey: [TerminalSummary]] = [:]
    /// The last screen each terminal showed on this phone while attached, which the switcher's
    /// card draws: kept as the terminal goes on, and forgotten as it closes or leaves its
    /// host's list.
    public private(set) var screens: [TerminalKey: TerminalFrame] = [:]
    /// What the phone says once each while it's open, one at a time, each for a few seconds: a
    /// device that joined (10.1). The first is said now; the others wait their turn.
    private(set) var notices: [String] = []

    /// What the phone says now, if anything.
    public var notice: String? { notices.first }

    @ObservationIgnored private var core: PhoneCore?
    @ObservationIgnored private let folder: URL
    @ObservationIgnored private let name: String
    @ObservationIgnored private let release: String
    @ObservationIgnored private var chats: [ChatKey: Weak<ChatSession>] = [:]
    @ObservationIgnored private var terminals: [TerminalKey: Weak<TerminalSession>] = [:]
    @ObservationIgnored private var resetting = false
    /// The pool as the last member state listed it, which the next is compared with; nil before
    /// the first, and while this phone is in no pool.
    @ObservationIgnored private var known: PoolListing?
    @ObservationIgnored private var noticing: Task<Void, Never>?
    /// What's written in each chat's composer and not sent yet, read from the folder as the
    /// phone starts.
    @ObservationIgnored private var drafts: [String: Draft] = [:]
    /// The draft written last, which the next waits for: they reach the folder in order.
    @ObservationIgnored private var keeping: Task<Void, Never>?

    /// A phone keeping its state in `folder`, called `name` on every device, of Koyo `release`:
    /// the core's in a folder of its own there, and the chats' drafts beside it.
    public init(folder: URL, name: String, release: String) {
        self.folder = folder
        drafts = Self.drafts(in: folder)
        self.name = name
        self.release = release
    }

    /// Starts the core with the key the Keychain keeps, made now on first launch.
    public func start() {
        do {
            let seed = try Seed.current()
            core = try PhoneCore(
                seed: seed,
                folder: folder.appending(path: "core"),
                name: name,
                release: release
            ) { [weak self] delivery in
                self?.take(delivery)
            }
            failure = nil
        } catch {
            failure = String(describing: error)
        }
    }

    /// What asking the core `request` came to, off the main thread: its answer or its failure;
    /// nil when no core ran to ask, as while this phone starts again under a new key, which is
    /// nothing a screen shows.
    public func ask(_ request: PhoneRequest) async -> Result<Answer, PhoneFailure>? {
        guard let core else { return nil }
        return await core.request(request)
    }

    /// The pool's hosts, by name: every member that listens somewhere.
    public var hosts: [Device] {
        devices.filter { $0.address != nil && $0.state != .thisDevice }
    }

    /// The pool's devices, this phone first, then by name.
    public var devices: [Device] {
        guard case .member(let devices, _) = state else { return [] }
        return devices.sorted { first, second in
            if (first.state == .thisDevice) != (second.state == .thisDevice) {
                return first.state == .thisDevice
            }
            return first.name.localizedStandardCompare(second.name) == .orderedAscending
        }
    }

    /// The device `key` names, as the core last said.
    public func device(_ key: DeviceKey) -> Device? {
        devices.first { $0.key == key }
    }

    /// The project known by `key`, as the core last listed it.
    public func project(_ key: Project.Key) -> Project? {
        projects.first { $0.key == key }
    }

    /// Follows `host`'s projects and the worktrees of each, which the core lists with every other
    /// host's as one, then as they change there (`take`). Its failure, if it failed.
    public func followProjects(on host: DeviceKey) async -> PhoneFailure? {
        switch await ask(.projects(host: host)) {
        case .failure(let failure): failure
        case .success, nil: nil
        }
    }

    /// What's written in `chat`'s composer and not sent, as it was left.
    public func draft(for chat: ChatKey) -> Draft {
        drafts[chat.kept] ?? Draft()
    }

    /// Keeps `draft` as what's written in `chat`'s composer, there again when the chat next
    /// opens, after a restart too, as the Mac keeps a chat's draft, a chat closed on another
    /// device included; an empty one is forgotten. Gives the writing of it to the folder.
    @discardableResult
    public func keep(_ draft: Draft, for chat: ChatKey) -> Task<Void, Never>? {
        guard drafts[chat.kept] ?? Draft() != draft else { return keeping }
        drafts[chat.kept] = draft.isEmpty ? nil : draft
        let folder = folder
        let drafts = drafts
        let previous = keeping
        keeping = Task.detached {
            await previous?.value
            do {
                let written = try JSONEncoder().encode(drafts)
                try FileManager.default.createDirectory(
                    at: folder,
                    withIntermediateDirectories: true
                )
                try written.write(to: folder.appending(path: Self.draftsFile), options: .atomic)
            } catch {
                Self.log.error(
                    "couldn't keep the drafts: \(String(describing: error), privacy: .public)"
                )
            }
        }
        return keeping
    }

    private nonisolated static let draftsFile = "drafts.json"
    private nonisolated static let log = Logger(subsystem: "codes.koyo.phone", category: "drafts")

    /// The drafts kept in `folder`; none when none were.
    private static func drafts(in folder: URL) -> [String: Draft] {
        let file = folder.appending(path: draftsFile)
        guard FileManager.default.fileExists(atPath: file.path) else { return [:] }
        do {
            return try JSONDecoder().decode([String: Draft].self, from: Data(contentsOf: file))
        } catch {
            log.error(
                "couldn't read the drafts kept: \(String(describing: error), privacy: .public)"
            )
            return [:]
        }
    }

    /// Watches `host`'s chats: as they are now, then as the core says they change. Its failure,
    /// if it failed.
    public func watchThreads(on host: DeviceKey) async -> PhoneFailure? {
        await follow(.threads(host: host), store: \.threads[host]) { answer in
            guard case .threads(let listed) = answer else { return nil }
            return listed
        }
    }

    /// Follows `host`'s terminals: as they are now, then as the core says one opens, closes or is
    /// renamed. Its failure, if it failed.
    public func followTerminals(on host: DeviceKey) async -> PhoneFailure? {
        await follow(.terminals(host: host, worktree: nil), store: \.terminalLists[host]) {
            answer in
            guard case .terminals(let listed) = answer else { return nil }
            return listed
        }
    }

    /// Asks the core `request` and keeps in `store` what `pick` finds in its answer; what the
    /// core says of it after comes as updates (`take`). Its failure, if it failed.
    private func follow<Listed>(
        _ request: PhoneRequest,
        store: ReferenceWritableKeyPath<Phone, Listed?>,
        pick: (Answer) -> Listed?
    ) async -> PhoneFailure? {
        switch await ask(request) {
        case .success(let answer):
            if let listed = pick(answer) { self[keyPath: store] = listed }
            return nil
        case .failure(let failure):
            return failure
        case nil:
            return nil
        }
    }

    func register(_ session: ChatSession) {
        chats[session.key] = Weak(session)
    }

    func register(_ session: TerminalSession) {
        terminals[session.key] = Weak(session)
    }

    func take(_ delivery: Delivery) {
        switch delivery {
        case .update(.state(let state)):
            self.state = state
            let listing = PoolListing(state)
            if let listing { say(Words.joined(before: known, now: listing)) }
            known = listing
            if state == .removed { forgetAndStartAgain() }
        case .update(.projects(let listed)):
            projects = listed
        case .update(.threads(let host, let listed)):
            threads[host] = listed
        case .update(.terminals(let host, let listed)):
            terminalLists[host] = listed
            let kept = Set(listed.map { TerminalKey(host: host, terminal: $0.record.handle) })
            screens = screens.filter { $0.key.host != host || kept.contains($0.key) }
        case .update(.thread(let host, let view)):
            chats[ChatKey(host: host, thread: view.id)]?.value?.show(view)
        case .update(.terminalLink(let host, let terminal, let attached)):
            terminals[TerminalKey(host: host, terminal: terminal)]?.value?.link(attached)
        case .update(.terminalClosed(let host, let terminal)):
            let key = TerminalKey(host: host, terminal: terminal)
            screens[key] = nil
            terminals[key]?.value?.end()
        case .frames(let frames):
            for frame in frames {
                let key = TerminalKey(host: frame.host, terminal: frame.terminal)
                screens[key] = frame
                terminals[key]?.value?.show(frame)
            }
        }
    }

    /// Says each of `said` in turn, after those waiting, each for a few seconds.
    private func say(_ said: [String]) {
        notices += said
        guard noticing == nil, !notices.isEmpty else { return }
        noticing = Task { [weak self] in
            while true {
                try? await Task.sleep(for: .seconds(5))
                guard let self else { return }
                notices.removeFirst()
                if notices.isEmpty {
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
        screens = [:]
        chats = [:]
        terminals = [:]
        drafts = [:]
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

/// The pool's devices as a member state lists them, with the count of this phone's own joins
/// they came under: what the next state is compared with.
struct PoolListing {
    let devices: [Device]
    let joins: UInt64

    /// What `state` lists; nil in no pool.
    init?(_ state: PhoneState) {
        guard case .member(let devices, let joins) = state else { return nil }
        self.devices = devices
        self.joins = joins
    }
}

/// What's written in a chat's composer and not sent yet: its text, and the photos picked for it.
public struct Draft: Codable, Hashable, Sendable {
    public var text = ""
    public var photos: [FileToSend] = []

    public init(text: String = "", photos: [FileToSend] = []) {
        self.text = text
        self.photos = photos
    }

    var isEmpty: Bool { text.isEmpty && photos.isEmpty }
}

extension ChatKey {
    /// How the drafts' file names the chat.
    var kept: String { "\(host.hex)/\(thread)" }
}

/// A reference that doesn't keep what it refers to: a screen's session lives as long as the
/// screen.
struct Weak<Value: AnyObject> {
    weak var value: Value?

    init(_ value: Value) { self.value = value }
}
