import Foundation

public enum ItemStatus: String, Decodable, Hashable, Sendable {
    case pending, running, completed, failed, declined, interrupted
}

public enum NoticeLevel: String, Decodable, Hashable, Sendable {
    case info, warning, error
}

public enum TodoStatus: String, Decodable, Hashable, Sendable {
    case pending, completed
    case inProgress = "in_progress"
}

/// What an item of a chat holds, by its `kind`, with its `payload`.
public enum ItemBody: Hashable, Sendable {
    public struct Tool: Decodable, Hashable, Sendable {
        public let name: String
        /// What kind of tool it is, `command`, `read`, `edit`, `search`, `web`, `mcp`, `agent`,
        /// `todo`, `skill` or `other`, which its line is marked by.
        public let family: String
        public let label: String
        public let output: String?
        /// What an edit changed, hunk by hunk.
        public let patch: [Hunk]?
        /// How a command ended.
        public let exitCode: Int?
    }

    /// A hunk of what an edit changed: where it starts and how long it is before and after, and
    /// its lines, each marked as a unified diff marks it, `+`, `-` or a space.
    public struct Hunk: Decodable, Hashable, Sendable {
        public let oldStart: Int
        public let oldLines: Int
        public let newStart: Int
        public let newLines: Int
        public let lines: [String]
    }

    public struct Todo: Decodable, Hashable, Sendable {
        public let text: String
        public let status: TodoStatus
    }

    public struct Subagent: Decodable, Hashable, Sendable {
        public let description: String
        public let summary: String?
        public let progress: String?
    }

    public struct Compaction: Decodable, Hashable, Sendable {
        public let before: Int?
        public let after: Int?
    }

    case userMessage(text: String, attachments: [Attachment])
    case assistantText(String)
    case reasoning(String)
    case tool(Tool)
    case todos([Todo])
    case request(id: String)
    case subagent(Subagent)
    case compaction(Compaction)
    case notice(NoticeLevel, String)
    /// A kind this build doesn't know, which a newer host may send.
    case unknown(kind: String)
}

/// An item of a chat: a message, an answer, a piece of work.
public struct Item: Decodable, Hashable, Sendable, Identifiable {
    public let id: String
    public let runId: String
    public let status: ItemStatus
    public let body: ItemBody

    private enum CodingKeys: String, CodingKey {
        case id, runId, status, kind, payload
    }

    private struct Text: Decodable { let text: String }
    private struct Message: Decodable {
        let text: String
        let attachments: [Attachment]
    }
    private struct Todos: Decodable { let todos: [ItemBody.Todo] }
    private struct RequestRef: Decodable { let requestId: String }
    private struct Notice: Decodable {
        let level: NoticeLevel
        let text: String
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        runId = try container.decode(String.self, forKey: .runId)
        status = try container.decode(ItemStatus.self, forKey: .status)
        let kind = try container.decode(String.self, forKey: .kind)
        func payload<T: Decodable>(_ type: T.Type) throws -> T {
            try container.decode(T.self, forKey: .payload)
        }
        switch kind {
        case "user_message":
            let message = try payload(Message.self)
            body = .userMessage(text: message.text, attachments: message.attachments)
        case "assistant_text": body = .assistantText(try payload(Text.self).text)
        case "reasoning": body = .reasoning(try payload(Text.self).text)
        case "tool": body = .tool(try payload(ItemBody.Tool.self))
        case "todos": body = .todos(try payload(Todos.self).todos)
        case "request": body = .request(id: try payload(RequestRef.self).requestId)
        case "subagent": body = .subagent(try payload(ItemBody.Subagent.self))
        case "compaction": body = .compaction(try payload(ItemBody.Compaction.self))
        case "notice":
            let notice = try payload(Notice.self)
            body = .notice(notice.level, notice.text)
        default: body = .unknown(kind: kind)
        }
    }
}
