import Foundation

package enum ItemStatus: String, Decodable, Hashable, Sendable {
    case pending, running, completed, failed, declined, interrupted
}

package enum NoticeLevel: String, Decodable, Hashable, Sendable {
    case info, warning, error
}

package enum TodoStatus: String, Decodable, Hashable, Sendable {
    case pending, completed
    case inProgress = "in_progress"
}

/// What an item of a chat holds, by its `kind`, with its `payload`.
package enum ItemBody: Hashable, Sendable {
    package struct Tool: Decodable, Hashable, Sendable {
        package let name: String
        /// What kind of tool it is, `command`, `read`, `edit`, `search`, `web`, `mcp`, `agent`,
        /// `todo`, `skill` or `other`, which its line is marked by.
        package let family: String
        package let label: String
        package let output: String?
        /// What an edit changed, hunk by hunk.
        package let patch: [Hunk]?
        /// How a command ended.
        package let exitCode: Int?
        /// The pictures it gave back.
        package let images: [Attachment]
    }

    /// A hunk of what an edit changed: where it starts and how long it is before and after, and
    /// its lines, each marked as a unified diff marks it, `+`, `-` or a space.
    package struct Hunk: Decodable, Hashable, Sendable {
        package let oldStart: Int
        package let oldLines: Int
        package let newStart: Int
        package let newLines: Int
        package let lines: [String]
    }

    package struct Todo: Decodable, Hashable, Sendable {
        package let text: String
        package let status: TodoStatus
    }

    package struct Subagent: Decodable, Hashable, Sendable {
        package let description: String
        package let agentType: String?
        package let summary: String?
        package let threadId: String?
        package let progress: String?
    }

    package struct Compaction: Decodable, Hashable, Sendable {
        package let before: Int?
        package let after: Int?
    }

    case userMessage(text: String, attachments: [Attachment])
    /// What the agent answered, and the pictures it shows or links to, once it's whole.
    case assistantText(String, images: [Attachment])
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
package struct Item: Decodable, Hashable, Sendable, Identifiable {
    package let id: String
    package let runId: String
    package let status: ItemStatus
    package let body: ItemBody
    /// When a message was sent or an answer begun; nil for one from before that was kept, and for
    /// anything else, which says no time.
    package let at: Date?

    private enum CodingKeys: String, CodingKey {
        case id, runId, status, kind, payload, at
    }

    private struct Text: Decodable {
        let text: String
        let images: [Attachment]
    }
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

    private init(id: String, runId: String, status: ItemStatus, body: ItemBody, at: Date?) {
        self.id = id
        self.runId = runId
        self.status = status
        self.body = body
        self.at = at
    }

    /// The pictures it has: those its message attached, its tool gave back or its answer shows.
    package var pictures: [Attachment] {
        switch body {
        case .userMessage(_, let attachments): attachments.filter(\.isPicture)
        case .tool(let tool): tool.images.filter(\.isPicture)
        case .assistantText(_, let images): images
        default: []
        }
    }

    /// Whether text streams into it as its agent writes it: an answer's words or a thought's.
    package var streams: Bool {
        switch body {
        case .assistantText, .reasoning: true
        default: false
        }
    }

    /// The item with `text` grown at the end of what streams in it, as the core grows it
    /// (`Replica::append`): an answer's words or a thought's; an item of any other kind, which
    /// nothing streams into, as it is.
    package func appending(_ text: String) -> Item {
        let grown: ItemBody
        switch body {
        case .assistantText(let held, let images):
            grown = .assistantText(held + text, images: images)
        case .reasoning(let held): grown = .reasoning(held + text)
        default: return self
        }
        return Item(id: id, runId: runId, status: status, body: grown, at: at)
    }

    package init(from decoder: any Decoder) throws {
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
        case "assistant_text":
            let answer = try payload(Text.self)
            body = .assistantText(answer.text, images: answer.images)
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
        at =
            switch body {
            case .userMessage, .assistantText:
                try container.decodeIfPresent(HostTime.self, forKey: .at)?.date
            default: nil
            }
    }
}
