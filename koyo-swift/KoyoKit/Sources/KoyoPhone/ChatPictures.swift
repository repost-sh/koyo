import Foundation
import KoyoWire
import os

/// The pictures of chats read from their hosts, each kept in the system's caches, which the system
/// empties as it needs the room, in a folder of its host's. One asked for twice at once is read
/// once, and the small copies asked for at the same time are read together, in one go. Those a
/// person is about to want are read ahead: every small copy first, many at a time, then the larger
/// ones, those asked for last before the rest; one a screen asks for goes at once, whatever waits.
@MainActor
final class ChatPictures {
    /// Reads what it's asked of a host into the folder it's given: a picture, or the small copies of
    /// many, each by its name. What can't be read is left out.
    struct Reader {
        let one: @MainActor (Key, URL) async -> URL?
        let small: @MainActor (DeviceKey, [String], URL) async -> [String: URL]
    }

    /// A copy of a picture of a chat on `host`.
    struct Key: Hashable {
        let host: DeviceKey
        let file: String
        let copy: PictureCopy
    }

    /// How many reads ahead go on at once, and how many small copies one reads.
    private static let most = 4
    private static let together = 24

    private let reader: Reader
    private let directory = URL.cachesDirectory.appending(
        path: "chat-pictures",
        directoryHint: .isDirectory
    )
    private var reading: [Key: Task<URL?, Never>] = [:]
    /// The small copies of each host's asked for just now, and what reads them as one.
    private var asked: [DeviceKey: [String]] = [:]
    private var gathered: [DeviceKey: Task<[String: URL], Never>] = [:]
    /// What's to be read ahead, next first, and how many reads of it go on.
    private var ahead: [PictureCopy: [Key]] = [:]
    private var running = 0
    /// What was read since the phone started, which isn't read ahead again.
    private var known: Set<Key> = []

    init(reader: Reader) { self.reader = reader }

    /// Where `picture` of a chat on `host` is on the phone as `copy`, read from the host the first
    /// time; nil while it can't be, which the picture's place in the chat shows.
    func url(
        of picture: Attachment,
        on host: DeviceKey,
        as copy: PictureCopy
    ) async -> URL? {
        await url(of: Key(host: host, file: picture.file, copy: copy))
    }

    private func url(of key: Key) async -> URL? {
        if let running = reading[key] { return await running.value }
        guard key.copy == .thumbnail else {
            return await start(key) { [reader, folder = folder(of: key.host)] in
                await reader.one(key, folder)
            }.value
        }
        asked[key.host, default: []].append(key.file)
        let gathered = gathered[key.host] ?? gather(on: key.host)
        return await start(key) { await gathered.value[key.file] }.value
    }

    /// Has `read` read what `key` names, for all that ask for it until then.
    private func start(
        _ key: Key,
        _ read: @escaping @MainActor () async -> URL?
    ) -> Task<URL?, Never> {
        let task = Task {
            let url = await read()
            reading[key] = nil
            if url != nil { known.insert(key) }
            return url
        }
        reading[key] = task
        return task
    }

    /// Reads together the small copies asked of `host` until the screen has asked for all it draws
    /// now.
    private func gather(on host: DeviceKey) -> Task<[String: URL], Never> {
        let task = Task {
            await Task.yield()
            gathered[host] = nil
            let files = asked.removeValue(forKey: host) ?? []
            return await reader.small(host, files, folder(of: host))
        }
        gathered[host] = task
        return task
    }

    private func folder(of host: DeviceKey) -> URL {
        directory.appending(path: host.hex, directoryHint: .isDirectory)
    }

    /// Reads `pictures` of a chat on `host` ahead as `copy`, in their order, before what waited
    /// already.
    func readAhead(_ pictures: [Attachment], on host: DeviceKey, as copy: PictureCopy) {
        let asked = pictures.map { Key(host: host, file: $0.file, copy: copy) }
            .filter { !known.contains($0) && reading[$0] == nil }
        guard !asked.isEmpty else { return }
        let again = Set(asked)
        ahead[copy] = asked + (ahead[copy] ?? []).filter { !again.contains($0) }
        advance()
    }

    private func advance() {
        while running < Self.most, let next = nextAhead() {
            let reads = begin(next)
            running += 1
            Task {
                for read in reads { _ = await read.value }
                running -= 1
                advance()
            }
        }
    }

    /// Starts reading `keys`: small copies of one host's together, or one that's larger.
    private func begin(_ keys: [Key]) -> [Task<URL?, Never>] {
        guard let first = keys.first, first.copy == .thumbnail else {
            return keys.map { key in Task { await url(of: key) } }
        }
        let together = Task {
            await reader.small(first.host, keys.map(\.file), folder(of: first.host))
        }
        return keys.map { key in start(key) { await together.value[key.file] } }
    }

    /// What's read ahead next, taken off what waits; nil once nothing does.
    private func nextAhead() -> [Key]? {
        for (copy, most) in [(PictureCopy.thumbnail, Self.together), (.screen, 1)] {
            let waiting = (ahead[copy] ?? []).filter { !known.contains($0) && reading[$0] == nil }
            let next = waiting.prefix(most).prefix { $0.host == waiting.first?.host }
            ahead[copy] = Array(waiting.dropFirst(next.count))
            if !next.isEmpty { return Array(next) }
        }
        return nil
    }

    /// Forgets every picture, as the phone leaves its pool.
    func clear() {
        reading = [:]
        asked = [:]
        gathered = [:]
        ahead = [:]
        known = []
        let directory = directory
        Task.detached(priority: .utility) {
            try? FileManager.default.removeItem(at: directory)
        }
    }
}

extension Phone {
    /// What has the core read a chat's pictures from their host.
    var pictureReader: ChatPictures.Reader {
        ChatPictures.Reader { [weak self] picture, folder in
            let asked = PhoneRequest.readFile(
                host: picture.host,
                file: picture.file,
                rendition: picture.copy == .whole ? .whole : .screen,
                folder: folder.path
            )
            guard case .file(let path) = await self?.answer(asked) else { return nil }
            return URL(filePath: path)
        } small: { [weak self] host, files, folder in
            let asked = PhoneRequest.readThumbnails(host: host, files: files, folder: folder.path)
            guard case .thumbnails(let paths) = await self?.answer(asked) else { return [:] }
            return paths.mapValues { URL(filePath: $0) }
        }
    }

    /// What a chat's host answers when asked for its pictures; nil, the log saying why, when it
    /// can't.
    func answer(_ asked: PhoneRequest) async -> Answer? {
        switch await ask(asked) {
        case .success(let answer):
            return answer
        case .failure(let failed):
            Diagnostics.logger("chats").warning(
                "asking for a chat's pictures: \(failed.says, privacy: .public)"
            )
            return nil
        case nil:
            return nil
        }
    }
}
