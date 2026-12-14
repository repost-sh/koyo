import Foundation

/// The agent a chat runs, which its badge and its composer name.
public enum Provider: Hashable, Sendable, Decodable {
    case claude
    case gemini
    case antigravity
    /// One this build doesn't know by name, which a newer host may run.
    case other(String)

    public init(from decoder: any Decoder) throws {
        let name = try decoder.singleValueContainer().decode(String.self)
        self =
            switch name {
            case "claude": .claude
            case "gemini": .gemini
            case "antigravity": .antigravity
            default: .other(name)
            }
    }
}

/// Whether a chat is idle, working, or failed, as a list shows it.
public enum ChatStatus: String, Decodable, Hashable, Sendable {
    case idle, working, failed
}

/// A chat in a host's list (`ThreadSummary`).
public struct ThreadSummary: Decodable, Hashable, Sendable, Identifiable {
    public let id: String
    public let cwd: String
    public let title: String
    /// The agent it runs, which its badge shows.
    public let provider: Provider
    public let status: ChatStatus
    /// Whether a turn ended since a person last looked at it.
    public let unread: Bool
    /// What was said in it last, which its card in the switcher shows; nil before anything was.
    public let said: String?
    /// Whether a tab shows it: the chats open on every device (D13).
    public let tabOpen: Bool
}

/// A chat's own record (`Thread`), what a new chat is answered with.
public struct ChatThread: Decodable, Hashable, Sendable {
    public let id: String
    public let cwd: String
    public let title: String
    /// The agent it runs, which its composer names.
    public let provider: Provider
    /// The model it runs on; nil for the one its agent's settings choose.
    public let model: String?
    /// How hard it thinks; nil for its model's own.
    public let effort: Effort?
    /// What it may do without asking; nil for what its agent's settings say.
    public let permission: PermissionMode?
    /// Whether it plans first.
    public let plan: Bool
    /// Whether a tab shows it: false once it's closed, on any device (D13).
    public let tabOpen: Bool
}
