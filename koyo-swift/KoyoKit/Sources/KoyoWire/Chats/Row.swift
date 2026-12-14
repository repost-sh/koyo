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

    package init(from decoder: any Decoder) throws {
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

/// An item of work a row shows, by its place in the thread's items, and how much of it shows
/// until a person opens it, as the verbosity the phone chose has it.
package struct WorkShown: Decodable, Hashable, Sendable {
    package let item: Int
    package let shows: Shows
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
