import Foundation

/// A terminal on a host, as its daemon lists it.
public struct TerminalRecord: Decodable, Hashable, Sendable, Identifiable {
    public struct Place: Decodable, Hashable, Sendable {
        public let path: String
    }

    /// How its program stands, as the daemon says.
    public let status: TerminalStatus
    /// Why it stands so: `prompt` when the shell waits at its prompt.
    public let statusReason: String
    public let handle: String
    public let worktree: Place?
    public let name: String
    public let title: String?
    public let cwd: String

    public var id: String { handle }

    private enum CodingKeys: String, CodingKey {
        case status, handle, worktree, name, title, cwd
        case statusReason = "status_reason"
    }

    /// What it shows as: what its program titled it, else its name.
    public var shown: String {
        if let title, !title.isEmpty { return title }
        return name
    }
}

/// How a terminal's program stands, as its daemon says (`Status`).
public enum TerminalStatus: Hashable, Sendable, Decodable {
    case running
    case idle
    case needsInput
    case exited
    case unknown
    /// A word this build doesn't know, which a newer daemon may say.
    case other(String)

    public init(from decoder: any Decoder) throws {
        let word = try decoder.singleValueContainer().decode(String.self)
        self =
            switch word {
            case "running": .running
            case "idle": .idle
            case "needs_input": .needsInput
            case "exited": .exited
            case "unknown": .unknown
            default: .other(word)
            }
    }
}

/// A terminal in a list: its record, and the last of its screen.
public struct TerminalSummary: Decodable, Hashable, Sendable {
    public let record: TerminalRecord
    public let preview: String
}

extension TerminalRecord {
    /// Whether closing it ends something running, as the Mac decides before it asks
    /// (`terminals/stop.rs`): not once its program exited, nor while its shell waits at its
    /// prompt.
    var busy: Bool {
        switch status {
        case .exited: false
        case .idle: statusReason != "prompt"
        case .running, .needsInput, .unknown, .other: true
        }
    }

}
