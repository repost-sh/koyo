import Foundation
import KoyoWire

/// Chat session lookup, LRU & disk retention, thread-list pruning, and background preloading on
/// `Phone`.
extension Phone {
    /// Watches `host`'s chats: as they are now, then as the core says they change. Its failure,
    /// if it failed.
    package func watchThreads(on host: DeviceKey) async -> PhoneFailure? {
        await perform(.threads(host: host)) { answer in
            if case .threads(let listed) = answer { applyThreads(listed, on: host) }
        }
    }

    /// The chat `key` on its host, the one session every screen showing it shares, retained in the
    /// bounded LRU cache. Pass `loadDisk: false` from background preloading so disk fallback only
    /// runs on interactive opens that race ahead of startup prehydration.
    package func chat(_ key: ChatKey, loadDisk: Bool = true) -> ChatSession {
        let existed = chats[key]?.value != nil
        let session = session(for: key)
        if !existed, loadDisk, let cached = chatDiskCache.load(key), session.restoreCached(cached) {
            chatCache.notifyWarmed([session])
        }
        chatCache.retain(session)
        return session
    }

    /// Updates the background preload queue for `hosts` in `preferred` visual order without
    /// cancelling already-in-flight warms when unrelated threads update.
    package func syncPreload(
        on hosts: Set<DeviceKey>,
        preferred: [ChatKey],
        paused: Bool,
        onWarmAnswers: (@Sendable ([String]) -> Void)? = nil
    ) {
        chatCache.syncPreload(
            on: hosts,
            preferred: preferred,
            paused: paused,
            phone: self,
            onWarmAnswers: onWarmAnswers
        )
    }

    /// Prioritizes preloading `key` immediately when its row scrolls into view in the List.
    package func prioritizePreload(_ key: ChatKey, updatedAt: String? = nil) {
        chatCache.prioritize(key, updatedAt: updatedAt, on: self)
    }

    func existingChat(_ key: ChatKey) -> ChatSession? {
        chats[key]?.value
    }

    func takeThread(_ view: ThreadView, on host: DeviceKey, raw: Data?) {
        let key = ChatKey(host: host, thread: view.id)
        if let raw { chatDiskCache.save(raw, for: key) }
        if let held, chats[key]?.value?.rows.isEmpty == false {
            held.hold(view, of: key)
        } else if let session = chats[key]?.value {
            session.show(view)
            chatCache.markWarmed(key, updatedAt: updatedAt(of: key))
            chatCache.notifyWarmed([session])
        }
    }

    func applyThreads(_ listed: [ThreadSummary], on host: DeviceKey) {
        threads[host] = listed
        let open = Set(listed.lazy.filter(\.tabOpen).map(\.id))
        chatCache.prune(on: host, keeping: open)
        chatDiskCache.prune(on: host, keeping: open)
        let missing = listed.compactMap { summary -> ChatKey? in
            guard summary.tabOpen else { return nil }
            let key = ChatKey(host: host, thread: summary.id)
            return chats[key]?.value == nil ? key : nil
        }
        prehydrateFromDisk(Array(missing.prefix(ChatCache.maxRetained)))
    }

    func updatedAt(of key: ChatKey) -> String? {
        threads[key.host]?.first { $0.id == key.thread }?.updatedAt
    }

    private func session(for key: ChatKey) -> ChatSession {
        if let existing = chats[key]?.value {
            return existing
        }
        let made = ChatSession(phone: self, key: key)
        chats[key] = Weak(made)
        return made
    }

    /// Loads unprobed cached `ThreadView` snapshots from disk off `@MainActor` so tapping any
    /// recently seen chat after cold launch hits RAM with zero disk I/O or JSON decoding on tap.
    private func prehydrateFromDisk(_ keys: [ChatKey]) {
        guard !keys.isEmpty else { return }
        let disk = chatDiskCache
        Task.detached(priority: .userInitiated) { [weak self] in
            let loaded = await disk.loadUnprobed(keys)
            guard !loaded.isEmpty else { return }
            await MainActor.run { [weak self] in
                guard let self else { return }
                var restored: [ChatSession] = []
                for (key, view) in loaded {
                    let session = session(for: key)
                    if session.restoreCached(view) {
                        chatCache.retain(session)
                        restored.append(session)
                    }
                }
                if !restored.isEmpty {
                    chatCache.notifyWarmed(restored)
                }
            }
        }
    }
}
