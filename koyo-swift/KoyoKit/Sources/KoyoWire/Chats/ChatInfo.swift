import Foundation

/// What a chat's info page shows of the chat, as the core works it out by the rules the Mac's
/// details card goes by (`koyo_phone::Info`): its subagents, how full its conversation is, and how
/// far the plan of its task has come.
package struct ChatInfo: Decodable, Hashable, Sendable {
    /// Its subagents, in the order they started.
    package let subagents: [Agent]
    /// How full the conversation is; nil until a run said.
    package let context: Context?
    /// The plan its agent keeps of its task; nil while it keeps none.
    package let progress: Plan?

    /// A subagent: what it was asked to do, how it's doing and since when.
    package struct Agent: Decodable, Hashable, Sendable, Identifiable {
        package let id: String
        package let description: String
        /// "Running", "Completed", "Failed".
        package let says: String
        /// Whether it works now, rather than being done with.
        package let working: Bool
        package let failed: Bool
        package let timed: Timed?
    }

    /// How full a conversation is.
    package struct Context: Decodable, Hashable, Sendable {
        package let percent: Int
        /// "42 % · 84k of 200k".
        package let says: String
        /// Whether it's about to want compacting.
        package let nearlyFull: Bool

        private enum CodingKeys: String, CodingKey {
            case percent, says
            case nearlyFull = "nearly_full"
        }
    }
}

/// From when something went on, and until when, nil while it goes on.
package struct Timed: Decodable, Hashable, Sendable {
    package let from: Date
    package let until: Date?

    private enum CodingKeys: String, CodingKey {
        case from, until
    }

    package init(from: Date, until: Date?) {
        self.from = from
        self.until = until
    }

    package init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        from = try container.decode(HostTime.self, forKey: .from).date
        until = try container.decodeIfPresent(HostTime.self, forKey: .until)?.date
    }
}

/// A time as a host writes it: ISO 8601 in UTC, to the millisecond.
struct HostTime: Decodable, Hashable, Sendable {
    let date: Date

    private static let written = Date.ISO8601FormatStyle(includingFractionalSeconds: true)

    init(from decoder: any Decoder) throws {
        let text = try decoder.singleValueContainer().decode(String.self)
        date = try Self.written.parse(text)
    }
}
