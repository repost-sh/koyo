import Foundation
import os

/// Thread-safe bounded LRU cache of parsed `[MarkdownSection]` trees for static assistant answers
/// so opening or switching chats skips CommonMark parsing on `@MainActor`, and background
/// preloading parses tail answers sequentially off the main thread before a chat opens.
final class MarkdownCache: Sendable {
    static let shared = MarkdownCache()

    private struct Entry {
        let sections: [MarkdownSection]
        var touched: UInt64
    }

    private struct Storage {
        var entries: [String: Entry] = [:]
        var tick: UInt64 = 0
    }

    private static let capacity = 512
    private static let maxCachedBytes = 65_536

    private let storage = OSAllocatedUnfairLock(initialState: Storage())
    private let prewarmer = Prewarmer()

    /// Returns cached sections for `text` in O(1) under lock, parsing and storing them on a miss.
    func sections(for text: String) -> [MarkdownSection] {
        guard text.utf8.count <= Self.maxCachedBytes else {
            return MarkdownReading().sections(of: text)
        }
        if let hit = lookup(text) {
            return hit
        }
        let parsed = MarkdownReading().sections(of: text)
        insert(parsed, for: text)
        return parsed
    }

    /// Enqueues `texts` for deduplicated background CommonMark parsing without locking on
    /// `@MainActor` or spawning unbounded concurrent tasks.
    func prewarm(_ texts: [String]) {
        guard !texts.isEmpty else { return }
        Task.detached(priority: .utility) { [self] in
            await prewarmer.enqueue(texts, into: self)
        }
    }

    private func contains(_ text: String) -> Bool {
        storage.withLock { $0.entries[text] != nil }
    }

    private func lookup(_ text: String) -> [MarkdownSection]? {
        storage.withLock { state in
            guard var entry = state.entries[text] else { return nil }
            state.tick &+= 1
            entry.touched = state.tick
            state.entries[text] = entry
            return entry.sections
        }
    }

    private func insert(_ sections: [MarkdownSection], for text: String) {
        storage.withLock { state in
            state.tick &+= 1
            state.entries[text] = Entry(sections: sections, touched: state.tick)
            if state.entries.count > Self.capacity,
                let oldest = state.entries.min(by: { $0.value.touched < $1.value.touched })?.key
            {
                state.entries.removeValue(forKey: oldest)
            }
        }
    }

    private actor Prewarmer {
        private var queued: [String] = []
        private var seen: Set<String> = []
        private var running = false

        func enqueue(_ texts: [String], into cache: MarkdownCache) {
            for text in texts where !text.isEmpty && text.utf8.count <= MarkdownCache.maxCachedBytes
            {
                if seen.insert(text).inserted {
                    queued.append(text)
                }
            }
            guard !running else { return }
            running = true
            while !queued.isEmpty {
                let text = queued.removeFirst()
                seen.remove(text)
                if !cache.contains(text) {
                    let parsed = MarkdownReading().sections(of: text)
                    cache.insert(parsed, for: text)
                }
            }
            running = false
        }
    }
}
