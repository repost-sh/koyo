import Foundation

/// The agent a chat runs, which its badge and its composer name.
package enum Provider: Hashable, Sendable, Decodable {
    case claude
    case gemini
    case antigravity
    case grok
    case opencode
    /// One this build doesn't know by name, which a newer host may run.
    case other(String)

    /// The ones this build knows by name.
    private static let known: [Provider] = [.claude, .gemini, .antigravity, .grok, .opencode]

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
        case .grok: "grok"
        case .opencode: "opencode"
        case .other(let name): name
        }
    }
}

/// A chat in a host's list (`ListedThread`).
package struct ThreadSummary: Decodable, Hashable, Sendable, Identifiable {
    package let id: String
    package let cwd: String
    package let title: String
    /// The agent it runs, which its badge shows.
    package let provider: Provider
    /// Whether a turn ended since a person last looked at it.
    package let unread: Bool
    /// Whether a tab shows it: the chats open on every device (D13).
    package let tabOpen: Bool
    /// When the chat was last updated on its host, used to know when a preloaded snapshot is stale.
    package let updatedAt: String?
    /// What goes on in it.
    package let activity: Activity

    package init(
        id: String,
        cwd: String,
        title: String,
        provider: Provider,
        unread: Bool,
        tabOpen: Bool,
        updatedAt: String? = nil,
        activity: Activity = Activity()
    ) {
        self.id = id
        self.cwd = cwd
        self.title = title
        self.provider = provider
        self.unread = unread
        self.tabOpen = tabOpen
        self.updatedAt = updatedAt
        self.activity = activity
    }
}

/// The parent chat and item that spawned a subagent's thread (`ThreadParent`).
package struct ThreadParent: Decodable, Hashable, Sendable {
    package let threadId: String
    package let itemId: String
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
    /// Chosen context window in tokens; nil for the model's default.
    package let contextWindow: Int?
    /// Whether a tab shows it: false once it's closed, on any device (D13).
    package let tabOpen: Bool
    /// The parent thread that started this subagent chat; nil for top-level chats.
    package let parent: ThreadParent?
    /// Provider session id once a turn has started; needed for forking.
    package let sessionId: String?
    /// Additional workspace directories granted to this chat (`--add-dir`).
    package let additionalDirectories: [String]
    /// Custom agent profile name (`--agent`), if any.
    package let agent: String?

    private enum CodingKeys: String, CodingKey {
        case id, cwd, title, provider, model, effort, fast, permission, contextWindow, tabOpen
        case parent, sessionId, additionalDirectories, agent
    }

    package init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        cwd = try container.decode(String.self, forKey: .cwd)
        title = try container.decode(String.self, forKey: .title)
        provider = try container.decode(Provider.self, forKey: .provider)
        model = try container.decodeIfPresent(String.self, forKey: .model)
        effort = try container.decodeIfPresent(Effort.self, forKey: .effort)
        fast = try container.decode(Bool.self, forKey: .fast)
        permission = try container.decodeIfPresent(PermissionMode.self, forKey: .permission)
        contextWindow = try container.decodeIfPresent(Int.self, forKey: .contextWindow)
        tabOpen = try container.decode(Bool.self, forKey: .tabOpen)
        parent = try container.decodeIfPresent(ThreadParent.self, forKey: .parent)
        sessionId = try container.decodeIfPresent(String.self, forKey: .sessionId)
        additionalDirectories =
            try container.decodeIfPresent([String].self, forKey: .additionalDirectories) ?? []
        agent = try container.decodeIfPresent(String.self, forKey: .agent)
    }
}
