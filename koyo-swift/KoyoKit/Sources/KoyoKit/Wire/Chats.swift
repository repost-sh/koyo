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

public enum RequestStatus: String, Decodable, Hashable, Sendable {
    case pending, answered, cancelled, expired
}

/// One of the questions an agent asks, and the options it offers.
public struct Question: Decodable, Hashable, Sendable, Identifiable {
    public struct Option: Decodable, Hashable, Sendable {
        public let label: String
        public let description: String?
    }

    public let id: String
    public let header: String
    public let text: String
    public let multiSelect: Bool
    public let options: [Option]

    private enum CodingKeys: String, CodingKey {
        case id, header, multiSelect, options
        case text = "question"
    }
}

/// What an agent waits on a person for, by its `kind`.
public enum RequestPayload: Hashable, Sendable {
    public struct Approval: Decodable, Hashable, Sendable {
        public struct Session: Decodable, Hashable, Sendable { public let label: String }
        public let title: String
        public let label: String
        public let detail: String
        public let reason: String?
        public let allowSession: Session?
    }

    case approval(Approval)
    case question([Question])
    case plan(markdown: String)
    /// A kind this build doesn't know.
    case unknown
}

/// What an agent waits on a person for, and how it stands.
public struct AgentRequest: Decodable, Hashable, Sendable, Identifiable {
    public let id: String
    public let status: RequestStatus
    public let payload: RequestPayload

    private enum CodingKeys: String, CodingKey { case id, status, payload }
    private enum PayloadKeys: String, CodingKey { case kind, questions, markdown }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        status = try container.decode(RequestStatus.self, forKey: .status)
        let fields = try container.nestedContainer(keyedBy: PayloadKeys.self, forKey: .payload)
        switch try fields.decodeIfPresent(String.self, forKey: .kind) {
        case "approval":
            payload = .approval(
                try container.decode(RequestPayload.Approval.self, forKey: .payload)
            )
        case "question": payload = .question(try fields.decode([Question].self, forKey: .questions))
        case "plan": payload = .plan(markdown: try fields.decode(String.self, forKey: .markdown))
        default: payload = .unknown
        }
    }
}

/// Which row it is: the item it shows, or the run it says something of.
public struct RowID: Decodable, Hashable, Sendable {
    public let kind: String
    public let id: String

    public init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        kind = tagged.name
        id = try tagged.value()
    }
}

/// What a row shows, by places in the thread's items, runs and requests.
public enum RowKind: Hashable, Sendable {
    case user(item: Int, run: Int)
    /// Assistant text; `last` when it's the run's final answer.
    case answer(item: Int, run: Int, last: Bool)
    case work(items: [Int])
    case subagents(items: [Int])
    /// What a live run is working on, nil before there's anything to say.
    case live(item: Int?)
    /// A settled run's work, folded behind one line.
    case fold(run: Int)
    /// `asking` when it's the one a person can answer now.
    case request(item: Int, request: Int, asking: Bool)
    case compaction(item: Int)
    case notice(item: Int)
    case failure(run: Int)
    case stopped(run: Int)
    case files(run: Int)
    case queued(run: Int)
}

extension RowKind: Decodable {
    private struct Places: Decodable {
        let item: Int?
        let run: Int?
        let items: [Int]?
        let request: Int?
        let last: Bool?
        let asking: Bool?
    }

    public init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        let at = try tagged.value(Places.self)
        func need<T>(_ value: T?) throws -> T {
            guard let value else { throw tagged.unknown("row with these places") }
            return value
        }
        switch tagged.name {
        case "user": self = .user(item: try need(at.item), run: try need(at.run))
        case "answer":
            self = .answer(item: try need(at.item), run: try need(at.run), last: try need(at.last))
        case "work": self = .work(items: try need(at.items))
        case "subagents": self = .subagents(items: try need(at.items))
        case "live": self = .live(item: at.item)
        case "fold": self = .fold(run: try need(at.run))
        case "request":
            self = .request(
                item: try need(at.item),
                request: try need(at.request),
                asking: try need(at.asking)
            )
        case "compaction": self = .compaction(item: try need(at.item))
        case "notice": self = .notice(item: try need(at.item))
        case "failure": self = .failure(run: try need(at.run))
        case "stopped": self = .stopped(run: try need(at.run))
        case "files": self = .files(run: try need(at.run))
        case "queued": self = .queued(run: try need(at.run))
        default: throw tagged.unknown("row")
        }
    }
}

/// What a row says, as the Mac's timeline says it: its line, and a line for each item it
/// groups, in their order.
public struct RowWords: Decodable, Hashable, Sendable {
    public let line: String?
    public let lines: [String]
}

/// A row of a chat's timeline, as the core lays it out (`docs/chat.md` 5.3), with its words.
public struct Row: Decodable, Hashable, Sendable, Identifiable {
    public let id: RowID
    /// The latest change to what it shows.
    public let seq: Int
    public let kind: RowKind
    public let words: RowWords
}

/// An open chat as the phone shows it: what it holds, and its rows, which name its runs, items
/// and requests by their places here.
public struct ThreadView: Decodable, Hashable, Sendable {
    public let id: String
    public let thread: ChatThread
    public let runs: [Run]
    public let items: [Item]
    public let requests: [AgentRequest]
    public let rows: [Row]

    /// Whether a run of it is working now, which a person can stop.
    public var isWorking: Bool { runs.contains { $0.status.isLive } }

    /// How full the conversation is, as of the last run that said: what it holds and what it
    /// can, as the Mac's composer reads it (`Replica::context`).
    public var context: (held: Int, room: Int)? {
        runs.reversed().lazy.compactMap { run -> (held: Int, room: Int)? in
            guard let held = run.usage?.contextTokens, let room = run.usage?.contextWindow else {
                return nil
            }
            return (held, room)
        }.first
    }
}
