import Foundation
import KoyoWire

/// Lightweight on-disk cache of slim `Update.thread` JSON snapshots inside the phone's folder so
/// opening any previously seen or preloaded chat renders immediately on frame 0 even after cold
/// launch while the live subscription catches up in the background. Background disk I/O is
/// serialized and coalesced on a private actor so rapid turn updates never flood the filesystem.
final class ChatDiskCache: Sendable {
    private static let maxFiles = 40
    private let directory: URL
    private let store: Store

    init(folder: URL) {
        let dir = folder.appending(path: "chat-cache", directoryHint: .isDirectory)
        directory = dir
        store = Store(directory: dir)
    }

    /// Synchronous fallback read for an interactive cold open before background prehydration ends.
    func load(_ key: ChatKey) -> ThreadView? {
        Self.decode(at: Self.fileURL(for: key, in: directory), using: JSONDecoder())
    }

    /// Loads any unprobed `keys` from disk off `@MainActor`, reusing one `JSONDecoder` and
    /// remembering probed keys so missing files are not re-probed on subsequent thread list ticks.
    func loadUnprobed(_ keys: [ChatKey]) async -> [(ChatKey, ThreadView)] {
        await store.loadUnprobed(keys)
    }

    /// Coalesces and writes the latest slim `Update.thread` JSON bytes for `key` off `@MainActor`.
    func save(_ data: Data, for key: ChatKey) {
        Task.detached(priority: .utility) { [store] in
            await store.enqueueSave(data, for: key)
        }
    }

    /// Deletes cached files on `host` whose thread IDs left `keeping`, skipping the directory scan
    /// when no previously open thread was closed.
    func prune(on host: DeviceKey, keeping ids: Set<String>) {
        Task.detached(priority: .utility) { [store] in
            await store.prune(on: host, keeping: ids)
        }
    }

    /// Removes all cached snapshots from disk and resets in-memory probe/open tracking.
    func clear() {
        Task.detached(priority: .utility) { [store] in
            await store.clear()
        }
    }

    private static func decode(at url: URL, using decoder: JSONDecoder) -> ThreadView? {
        guard let data = try? Data(contentsOf: url),
            let update = try? decoder.decode(Update.self, from: data),
            case .thread(_, let view) = update
        else { return nil }
        return view
    }

    private static func fileURL(for key: ChatKey, in dir: URL) -> URL {
        let name = "\(sanitize(key.host.hex))-\(sanitize(key.thread)).json"
        return dir.appending(path: name)
    }

    private static func sanitize(_ raw: String) -> String {
        String(
            raw.map {
                $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-" || $0 == "_") ? $0 : "_"
            }
        )
    }

    private actor Store {
        private let directory: URL
        private var dirReady = false
        private var probed: Set<ChatKey> = []
        private var lastOpen: [DeviceKey: Set<String>] = [:]
        private var pendingWrites: [ChatKey: Data] = [:]
        private var flushing = false

        init(directory: URL) {
            self.directory = directory
        }

        func loadUnprobed(_ keys: [ChatKey]) -> [(ChatKey, ThreadView)] {
            let toProbe = keys.filter { probed.insert($0).inserted }
            guard !toProbe.isEmpty else { return [] }
            let decoder = JSONDecoder()
            var loaded: [(ChatKey, ThreadView)] = []
            for key in toProbe {
                let url = ChatDiskCache.fileURL(for: key, in: directory)
                if let view = ChatDiskCache.decode(at: url, using: decoder) {
                    loaded.append((key, view))
                }
            }
            return loaded
        }

        func enqueueSave(_ data: Data, for key: ChatKey) {
            probed.insert(key)
            pendingWrites[key] = data
            guard !flushing else { return }
            flushing = true
            while let (nextKey, nextData) = pendingWrites.popFirst() {
                write(nextData, for: nextKey)
            }
            flushing = false
        }

        func prune(on host: DeviceKey, keeping ids: Set<String>) {
            let previous = lastOpen.updateValue(ids, forKey: host)
            if let previous, previous.isSubset(of: ids) {
                return
            }
            let prefix = ChatDiskCache.sanitize(host.hex) + "-"
            let fm = FileManager.default
            guard let files = try? fm.contentsOfDirectory(atPath: directory.path) else { return }
            for name in files where name.hasPrefix(prefix) && name.hasSuffix(".json") {
                let start = name.index(name.startIndex, offsetBy: prefix.count)
                let end = name.index(name.endIndex, offsetBy: -5)
                let thread = String(name[start..<end])
                if !ids.contains(thread) {
                    try? fm.removeItem(at: directory.appending(path: name))
                }
            }
        }

        func clear() {
            pendingWrites.removeAll()
            probed.removeAll()
            lastOpen.removeAll()
            dirReady = false
            try? FileManager.default.removeItem(at: directory)
        }

        private func write(_ data: Data, for key: ChatKey) {
            let fm = FileManager.default
            if !dirReady {
                try? fm.createDirectory(at: directory, withIntermediateDirectories: true)
                dirReady = true
            }
            let url = ChatDiskCache.fileURL(for: key, in: directory)
            let isNew = !fm.fileExists(atPath: url.path)
            try? data.write(to: url, options: .atomic)
            if isNew {
                trim()
            }
        }

        private func trim() {
            let fm = FileManager.default
            let keys: Set<URLResourceKey> = [.contentModificationDateKey]
            guard
                let urls = try? fm.contentsOfDirectory(
                    at: directory,
                    includingPropertiesForKeys: Array(keys),
                    options: .skipsHiddenFiles
                ),
                urls.count > ChatDiskCache.maxFiles
            else { return }
            let stamped = urls.map { url in
                (
                    url,
                    (try? url.resourceValues(forKeys: keys).contentModificationDate)
                        ?? .distantPast
                )
            }
            let sorted = stamped.sorted { $0.1 > $1.1 }
            for (obsolete, _) in sorted.dropFirst(ChatDiskCache.maxFiles) {
                try? fm.removeItem(at: obsolete)
            }
        }
    }
}
