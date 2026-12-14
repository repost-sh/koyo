import Foundation

/// A file sent with a message.
public struct Attachment: Decodable, Hashable, Sendable {
    public let name: String
    public let mime: String
}

/// What a run's message said.
public struct Prompt: Decodable, Hashable, Sendable {
    public let text: String
    public let attachments: [Attachment]
}

public enum RunStatus: String, Decodable, Hashable, Sendable {
    case queued, starting, running, stopping, completed, interrupted, failed, removed

    public var isLive: Bool { self == .starting || self == .running || self == .stopping }
}

/// Why a run failed.
public struct Failure: Decodable, Hashable, Sendable {
    public let message: String
}

/// Who stopped a run.
public struct Stop: Decodable, Hashable, Sendable {
    public enum By: String, Decodable, Sendable { case person, host }
    public let by: By
}

/// A file a run changed, and by how many lines.
public struct FileChange: Decodable, Hashable, Sendable {
    public let path: String
    public let added: Int
    public let removed: Int
}

/// One turn of a chat: the message it answers and how it went.
public struct Run: Decodable, Hashable, Sendable, Identifiable {
    public let id: String
    public let status: RunStatus
    public let prompt: Prompt
    public let stop: Stop?
    public let failure: Failure?
    public let files: [FileChange]
    /// What it used, once its agent said.
    public let usage: Usage?
}

/// What a run used, as far as the composer shows it: how much the conversation holds now, and
/// how much its model can hold, each once the agent said.
public struct Usage: Decodable, Hashable, Sendable {
    public let contextTokens: Int?
    public let contextWindow: Int?
}
