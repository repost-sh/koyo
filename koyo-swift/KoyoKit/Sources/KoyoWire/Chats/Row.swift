import Foundation

/// Which row it is: the item it shows, or the run it says something of.
package struct RowID: Decodable, Hashable, Sendable {
    package let kind: String
    package let id: String

    package init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        kind = tagged.name
        id = try tagged.value()
    }
}

/// What a row shows, by places in the thread's items, runs and requests.
package enum RowKind: Hashable, Sendable {
    /// The person's message; `tail` when it's the last they said before the agent answered, whose
    /// bubble points at who said it, and `close` when the next they said comes right under it.
    case user(item: Int, run: Int, tail: Bool, close: Bool)
    /// Assistant text; `last` when it's the run's final answer, and `tail` when it's the last the
    /// agent said before the person did; `close` when the next it said comes right under it.
    case answer(item: Int, run: Int, last: Bool, tail: Bool, close: Bool)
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
    /// Over the first answer said since the person last read the chat.
    case unread
}

extension RowKind: Decodable {
    private struct Places: Decodable {
        let item: Int?
        let run: Int?
        let items: [Int]?
        let request: Int?
        let last: Bool?
        let tail: Bool?
        let close: Bool?
        let asking: Bool?
    }

    package init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        let at = try tagged.value(Places.self)
        func need<T>(_ value: T?) throws -> T {
            guard let value else { throw tagged.unknown("row with these places") }
            return value
        }
        switch tagged.name {
        case "user":
            self = .user(
                item: try need(at.item),
                run: try need(at.run),
                tail: try need(at.tail),
                close: try need(at.close)
            )
        case "answer":
            self = .answer(
                item: try need(at.item),
                run: try need(at.run),
                last: try need(at.last),
                tail: try need(at.tail),
                close: try need(at.close)
            )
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
        case "unread": self = .unread
        default: throw tagged.unknown("row")
        }
    }
}

/// What a row says, as the Mac's timeline says it: its line, and a line for each subagent it
/// lists or question it asked, in their order.
package struct RowWords: Decodable, Hashable, Sendable {
    package let line: String?
    package let lines: [String]
}

/// How much of a step of work shows until a person opens or closes it
/// (`koyo_agent_wire::verbosity::Shows`).
package enum Shows: String, Decodable, Hashable, Sendable {
    /// What it did, on one line that opens on what it gave back.
    case line = "Line"
    /// That line, and a few lines of what it gave back that open on the rest.
    case preview = "Preview"
    /// All it gave back.
    case all = "All"
}

/// An item of work a row shows, by its place in the thread's items, as the Mac's timeline shows
/// it (`koyo_agent_wire::details`): how much of it shows until a person opens it, as the
/// verbosity the phone chose has it, and its line.
package struct WorkShown: Decodable, Hashable, Sendable {
    package let item: Int
    package let shows: Shows
    package let line: String
    /// Whether it has anything to show under its line, which a touch opens.
    package let opens: Bool
    /// What an MCP tool was given, laid out to be read, which shows once all of it does.
    package let call: String?
    /// The few lines of what it printed that show until it's opened, when those leave some out.
    package let preview: OutputPreview?
    /// Lines added by an edit tool's patch, sent so collapsed rows need not carry full diffs.
    package let added: Int?
    /// Lines removed by an edit tool's patch, sent so collapsed rows need not carry full diffs.
    package let removed: Int?
}

/// A few lines of what a tool printed, as they show until it's opened: a command's last, which
/// say how it went, or any other tool's first; and the words that open the rest.
package struct OutputPreview: Decodable, Hashable, Sendable {
    package let kept: String
    package let more: String
}

/// A row of a chat's timeline, as the core lays it out (`docs/chat.md` 5.3), with its words.
package struct Row: Decodable, Hashable, Sendable, Identifiable {
    package let id: RowID
    /// The latest change to what it shows.
    package let seq: Int
    package let kind: RowKind
    package let words: RowWords
    /// The items of work it shows: of a row of work, each it groups; of a settled run's fold,
    /// each its lines are of, in their order. None for the other rows.
    package let work: [WorkShown]
}
