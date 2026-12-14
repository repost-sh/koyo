import Foundation

/// A file sent with a message.
package struct Attachment: Decodable, Hashable, Sendable {
    package let name: String
    package let mime: String
}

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
