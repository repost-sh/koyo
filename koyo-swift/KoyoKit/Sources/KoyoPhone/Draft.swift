import Foundation
import KoyoWire
import os

/// What's written in a chat's composer and not sent yet: its text, and the photos picked for it.
package struct Draft: Codable, Hashable, Sendable {
    package var text = ""
    package var photos: [FileToSend] = []

    package init(text: String = "", photos: [FileToSend] = []) {
        self.text = text
        self.photos = photos
    }

    /// Whether nothing is written and nothing picked: there's nothing to send, or to keep.
    package var isEmpty: Bool { text.isEmpty && photos.isEmpty }

    /// Puts `words`, said aloud, after what's written, a space between them.
    package mutating func say(_ words: String) {
        let words = words.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !words.isEmpty else { return }
        if let last = text.last, !last.isWhitespace { text += " " }
        text += words
    }

    private nonisolated static let file = "drafts.json"
    private nonisolated static let log = Diagnostics.logger("drafts")

    /// Reads the kept drafts from `folder`; none when none were written.
    static func read(in folder: URL) -> [String: Draft] {
        let path = folder.appending(path: file)
        guard FileManager.default.fileExists(atPath: path.path) else { return [:] }
        do {
            return try JSONDecoder().decode([String: Draft].self, from: Data(contentsOf: path))
        } catch {
            log.error(
                "couldn't read the drafts kept: \(String(describing: error), privacy: .public)"
            )
            return [:]
        }
    }

    /// Atomically writes `drafts` into `folder`.
    nonisolated static func write(_ drafts: [String: Draft], to folder: URL) {
        do {
            let written = try JSONEncoder().encode(drafts)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try written.write(to: folder.appending(path: file), options: .atomic)
        } catch {
            log.error("couldn't keep the drafts: \(String(describing: error), privacy: .public)")
        }
    }
}
