import KoyoWire

/// Bounded LRU retention, staleness tracking, and non-cancelling priority preloader for
/// `ChatSession` instances so opening any chat from the list or overview renders on frame 0.
@MainActor
final class ChatCache {
    /// How many recent chat sessions to retain in memory (strictly larger than the core's
    /// replica cache so every cached replica has a warm session ready on the main thread).
    static let maxRetained = 48
    /// How many open chats to proactively warm while the app is active on Home.
    static let maxPreloaded = 32
    /// Bounded concurrent preload RPCs so warming finishes quickly without flooding the link.
    static let maxConcurrency = 4

    /// A chat that needs a background preload or incremental catch-up.
    struct Target: Equatable, Sendable {
        let key: ChatKey
        let updatedAt: String?
    }

    private var retained: [ChatKey: ChatSession] = [:]
    private var order: [ChatKey] = []
    private var warmedAt: [ChatKey: String] = [:]
    private var inFlight: Set<ChatKey> = []
    private var queued: [Target] = []
    private var activeHosts: Set<DeviceKey> = []
    private var paused = false
    /// Optional hook invoked with tail answer texts whenever a chat snapshot arrives so the UI
    /// layer can pre-parse markdown off `@MainActor` before the chat opens.
    var onWarmAnswers: (@Sendable ([String]) -> Void)?

    /// Retains `session` as the most recently used chat, evicting the oldest if over capacity.
    func retain(_ session: ChatSession) {
        let key = session.key
        retained[key] = session
        if let index = order.firstIndex(of: key) {
            order.remove(at: index)
        }
        order.append(key)
        while order.count > Self.maxRetained {
            let evicted = order.removeFirst()
            retained.removeValue(forKey: evicted)
            warmedAt.removeValue(forKey: evicted)
        }
    }

    /// Marks `key` as fresh as of `updatedAt`.
    func markWarmed(_ key: ChatKey, updatedAt: String?) {
        warmedAt[key] = updatedAt ?? ""
    }

    /// Drops cached sessions on `host` whose thread IDs are no longer in `keeping`.
    func prune(on host: DeviceKey, keeping ids: Set<String>) {
        order.removeAll { key in
            guard key.host == host, !ids.contains(key.thread) else { return false }
            retained.removeValue(forKey: key)
            warmedAt.removeValue(forKey: key)
            return true
        }
    }

    /// Clears all retained sessions, freshness stamps, and pending preload targets.
    func clear() {
        retained.removeAll()
        order.removeAll()
        warmedAt.removeAll()
        inFlight.removeAll()
        queued.removeAll()
        activeHosts.removeAll()
    }

    /// Returns up to `maxPreloaded` open chats across `hosts` (preferring `preferred` visual order
    /// first, then newest `updatedAt` descending) that need warming or an incremental catch-up.
    func candidates(
        in threads: [DeviceKey: [ThreadSummary]],
        on hosts: Set<DeviceKey>,
        preferred: [ChatKey] = [],
        session: (ChatKey) -> ChatSession?
    ) -> [Target] {
        var byKey: [ChatKey: Target] = [:]
        for host in hosts {
            guard let summaries = threads[host] else { continue }
            for summary in summaries where summary.tabOpen {
                let key = ChatKey(host: host, thread: summary.id)
                byKey[key] = Target(key: key, updatedAt: summary.updatedAt)
            }
        }
        var ordered: [Target] = []
        var seen: Set<ChatKey> = []
        for key in preferred {
            if let target = byKey[key], seen.insert(key).inserted {
                ordered.append(target)
            }
        }
        let remaining = byKey.values
            .filter { !seen.contains($0.key) }
            .sorted { ($0.updatedAt ?? "") > ($1.updatedAt ?? "") }
        ordered.append(contentsOf: remaining)
        return ordered.prefix(Self.maxPreloaded).filter { target in
            needsWarm(target.key, updatedAt: target.updatedAt, session: session(target.key))
        }
    }

    /// Updates the pending preload queue in visual order without cancelling already-in-flight
    /// warms when unrelated threads tick `updatedAt`.
    func syncPreload(
        on hosts: Set<DeviceKey>,
        preferred: [ChatKey],
        paused: Bool,
        phone: Phone,
        onWarmAnswers: (@Sendable ([String]) -> Void)? = nil
    ) {
        if let onWarmAnswers { self.onWarmAnswers = onWarmAnswers }
        self.paused = paused
        activeHosts = hosts
        guard !paused, !hosts.isEmpty else {
            queued.removeAll()
            return
        }
        queued = candidates(
            in: phone.threads,
            on: hosts,
            preferred: preferred
        ) { phone.existingChat($0) }
        drain(on: phone)
    }

    /// Moves `key` to the front of the preload queue when its row scrolls into view in List mode.
    func prioritize(_ key: ChatKey, updatedAt: String?, on phone: Phone) {
        guard !paused, activeHosts.contains(key.host), !inFlight.contains(key) else { return }
        let stamp = updatedAt ?? phone.updatedAt(of: key)
        guard needsWarm(key, updatedAt: stamp, session: phone.existingChat(key)) else { return }
        let target = Target(key: key, updatedAt: stamp)
        if let index = queued.firstIndex(where: { $0.key == key }) {
            queued.remove(at: index)
        }
        queued.insert(target, at: 0)
        drain(on: phone)
    }

    /// Invokes `onWarmAnswers` with the tail assistant markdown strings of `sessions` in one batch
    /// so they are ready in cache before any chat mounts.
    func notifyWarmed(_ sessions: [ChatSession]) {
        guard let onWarmAnswers else { return }
        let texts = sessions.flatMap { $0.rows.suffix(20).compactMap(\.shows.answerText) }
        if !texts.isEmpty { onWarmAnswers(texts) }
    }

    private func needsWarm(_ key: ChatKey, updatedAt: String?, session: ChatSession?) -> Bool {
        if session?.isFollowed == true { return false }
        let stamp = updatedAt ?? ""
        if session?.thread != nil, warmedAt[key] == stamp { return false }
        return true
    }

    private func drain(on phone: Phone) {
        while !paused, inFlight.count < Self.maxConcurrency, !queued.isEmpty {
            let target = queued.removeFirst()
            guard !inFlight.contains(target.key) else { continue }
            let session = phone.chat(target.key, loadDisk: false)
            guard needsWarm(target.key, updatedAt: target.updatedAt, session: session) else {
                continue
            }
            inFlight.insert(target.key)
            session.expectPreload()
            Task { [weak self, weak phone] in
                guard let self, let phone else { return }
                let outcome = await phone.ask(
                    .warmThread(host: target.key.host, thread: target.key.thread)
                )
                inFlight.remove(target.key)
                if case .success? = outcome {
                    markWarmed(target.key, updatedAt: target.updatedAt)
                } else {
                    session.cancelPreload()
                }
                drain(on: phone)
            }
        }
    }
}
