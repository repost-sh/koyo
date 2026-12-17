import Foundation

/// How far the plan an agent keeps of a chat's task has come, and its phases.
package struct Plan: Decodable, Hashable, Sendable {
    /// How much of the task is done, from 0 to 1; nil while no phase counts.
    package let share: Double?
    /// The share, "40%".
    package let percent: String?
    /// Its phases done, of those not skipped: "2 of 5".
    package let count: String
    /// Whether every phase is over.
    package let closed: Bool
    package let timed: Timed?
    package let phases: [Phase]
    package let note: Note?
    /// When it's taken to have been left behind, unless it changes before then; nil once it's
    /// over and while the chat is at rest.
    package let doubted: Doubted?

    /// Where a step stands.
    package enum Status: String, Decodable, Hashable, Sendable {
        case pending, running, done, blocked, skipped
    }

    /// A phase's own line, or a sub-step's.
    package struct Step: Decodable, Hashable, Sendable, Identifiable {
        package let id: String
        package let title: String
        /// One sentence on what it covers.
        package let detail: String?
        package let status: Status
        /// Whether it's under way: running, or waiting on the person.
        package let open: Bool
        package let timed: Timed?
    }

    /// A phase of the plan: its own line, its sub-steps done of those not skipped, "1/3", nil when
    /// it has none, and its sub-steps.
    package struct Phase: Decodable, Hashable, Sendable, Identifiable {
        package let step: Step
        package let count: String?
        package let steps: [Step]

        package var id: String { step.id }

        private enum CodingKeys: String, CodingKey {
            case count, steps
        }

        package init(from decoder: any Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            step = try Step(from: decoder)
            count = try container.decodeIfPresent(String.self, forKey: .count)
            steps = try container.decode([Step].self, forKey: .steps)
        }
    }

    /// What's said under the plan, and which note it is.
    package struct Note: Decodable, Hashable, Sendable {
        package enum Kind: String, Decodable, Hashable, Sendable {
            /// The agent's line on what it's doing, while the chat works.
            case now
            /// The chat waits on the person.
            case waiting
            /// Nothing runs until the next message.
            case paused
        }

        package let kind: Kind
        package let says: String
    }

    /// When a plan is taken to have been left behind, and when it last changed, which is said then.
    package struct Doubted: Decodable, Hashable, Sendable {
        package let at: Date
        package let updated: Date

        private enum CodingKeys: String, CodingKey {
            case at, updated
        }

        package init(from decoder: any Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            at = try container.decode(HostTime.self, forKey: .at).date
            updated = try container.decode(HostTime.self, forKey: .updated).date
        }
    }
}
