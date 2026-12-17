import Foundation

/// The agent a chat runs, which its badge and its composer name.
package enum Provider: Hashable, Sendable, Decodable {
    case claude
    case gemini
    case antigravity
    case opencode
    /// One this build doesn't know by name, which a newer host may run.
    case other(String)

    /// The ones this build knows by name.
    private static let known: [Provider] = [.claude, .gemini, .antigravity, .opencode]

    package init(from decoder: any Decoder) throws {
        let name = try decoder.singleValueContainer().decode(String.self)
        self = Self.known.first { $0.id == name } ?? .other(name)
    }

    /// What the host calls it, as a request names it and the host's lists say it.
    package var id: String {
        switch self {
        case .claude: "claude"
        case .gemini: "gemini"
        case .antigravity: "antigravity"
        case .opencode: "opencode"
        case .other(let name): name
        }
    }
}

/// Whether a chat is idle, working, or failed, as a list shows it.
package enum ChatStatus: String, Decodable, Hashable, Sendable {
    case idle, working, failed
}

/// A chat in a host's list (`ThreadSummary`).
package struct ThreadSummary: Decodable, Hashable, Sendable, Identifiable {
    package let id: String
    package let cwd: String
    package let title: String
    /// The agent it runs, which its badge shows.
    package let provider: Provider
    package let status: ChatStatus
    /// Whether a turn ended since a person last looked at it.
    package let unread: Bool
    /// Whether a tab shows it: the chats open on every device (D13).
    package let tabOpen: Bool
    /// When the chat was last updated on its host, used to know when a preloaded snapshot is stale.
    package let updatedAt: String?

    package init(
        id: String,
        cwd: String,
        title: String,
        provider: Provider,
        status: ChatStatus,
        unread: Bool,
        tabOpen: Bool,
        updatedAt: String? = nil
    ) {
        self.id = id
        self.cwd = cwd
        self.title = title
        self.provider = provider
        self.status = status
        self.unread = unread
        self.tabOpen = tabOpen
        self.updatedAt = updatedAt
    }
}

/// A chat's own record (`Thread`), what a new chat is answered with.
package struct ChatThread: Decodable, Hashable, Sendable {
    package let id: String
    package let cwd: String
    package let title: String
    /// The agent it runs, which its composer names.
    package let provider: Provider
    /// The model it runs on; nil for the one its agent's settings choose.
    package let model: String?
    /// How hard it thinks; nil for its model's own.
    package let effort: Effort?
    /// Whether it goes Fast, on a model that can.
    package let fast: Bool
    /// What it may do without asking; nil for what its agent's settings say.
    package let permission: PermissionMode?
    /// Whether a tab shows it: false once it's closed, on any device (D13).
    package let tabOpen: Bool
}
