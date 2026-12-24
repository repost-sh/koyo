import Foundation

/// A file of a chat its host keeps: one sent with a message, or a picture a tool gave back or an
/// answer shows.
package struct Attachment: Decodable, Hashable, Sendable, Identifiable {
    /// The host's name for it, which no other file of the host's has.
    package let file: String
    package let name: String
    package let mime: String
    /// For a picture an answer shows: what it's written as there, the target of each image and link
    /// to it that differs.
    package let sources: [String]?
    /// When the host kept it; nil for one kept before it noted that.
    let keptAt: HostTime?
    /// For a picture an answer shows: what the answer calls it, where that's more than its name.
    package let title: String?

    /// What it's called, its file's name where the chat has no better.
    package var called: String { title ?? name }

    package var id: String { file }

    package var kept: Date? { keptAt?.date }
}

extension Attachment {
    /// A file not sent yet, which the phone keeps: named by where it is.
    package init(_ file: FileToSend) {
        self.init(
            file: file.path,
            name: file.name,
            mime: file.mime,
            sources: nil,
            keptAt: nil,
            title: nil
        )
    }
}

/// A file attached to a message, while it's composed and once it's sent: its name and its type.
package protocol AttachedFile {
    var name: String { get }
    var mime: String { get }
}

extension AttachedFile {
    /// Whether it's a picture, which a chat shows and opens as one.
    package var isPicture: Bool { mime.hasPrefix("image/") }
}

extension FileToSend: AttachedFile {}

extension Attachment: AttachedFile {}

/// What a run's message said.
package struct Prompt: Decodable, Hashable, Sendable {
    package let text: String
    package let attachments: [Attachment]
}

package enum RunStatus: String, Decodable, Hashable, Sendable {
    case queued, starting, running, stopping, completed, interrupted, failed, removed

    package var isLive: Bool { self == .starting || self == .running || self == .stopping }
}

/// Why a run failed.
package struct Failure: Decodable, Hashable, Sendable {
    package let message: String
}

/// Who stopped a run.
package struct Stop: Decodable, Hashable, Sendable {
    package enum By: String, Decodable, Sendable { case person, host }
    package let by: By
}

/// A file a run changed, and by how many lines.
package struct FileChange: Decodable, Hashable, Sendable {
    package let path: String
    package let added: Int
    package let removed: Int
}

/// One turn of a chat: the message it answers and how it went.
package struct Run: Decodable, Hashable, Sendable, Identifiable {
    package let id: String
    package let status: RunStatus
    package let prompt: Prompt
    package let stop: Stop?
    package let failure: Failure?
    package let files: [FileChange]
    /// What it used, once its agent said.
    package let usage: Usage?
}

/// What a run used, as far as the composer shows it: how much the conversation holds now, and
/// how much its model can hold, each once the agent said.
package struct Usage: Decodable, Hashable, Sendable {
    package let contextTokens: Int?
    package let contextWindow: Int?
}
