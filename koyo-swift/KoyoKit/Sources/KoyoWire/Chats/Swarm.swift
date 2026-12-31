import Foundation

/// Where a swarm member stands (`koyo_chat_api::swarm::SwarmMemberState`).
package enum SwarmMemberState: String, Decodable, Hashable, Sendable {
    case working
    case waiting
    case stopped
    case killed
}

/// A swarm's headline goal from `plan.json`.
package struct SwarmGoal: Decodable, Hashable, Sendable {
    package let title: String
    package let line: String
}

/// One outcome group of a swarm's plan.
package struct SwarmThread: Decodable, Hashable, Sendable, Identifiable {
    package let id: String
    package let title: String
    package let goal: String
    package let members: [String]
}

/// One member of a swarm.
package struct SwarmMember: Decodable, Hashable, Sendable, Identifiable {
    package let name: String
    package let role: String
    package let state: SwarmMemberState
    package let model: String?
    package let workspace: String?
    package let task: String?
    package let threadId: String?
    package let lastSeq: UInt64

    package var id: String { name }
}

/// One post on a swarm's shared board.
package struct SwarmPost: Decodable, Hashable, Sendable, Identifiable {
    package let seq: UInt64
    package let author: String
    package let text: String
    package let kind: String?
    package let channel: String?
    package let at: String?

    package var id: UInt64 { seq }
}

/// A screenshot flagged by a swarm worker on the board.
package struct SwarmScreenshot: Decodable, Hashable, Sendable, Identifiable {
    package let path: String
    package let caption: String
    package let author: String
    package let seq: UInt64

    package var id: String { "\(seq)-\(path)" }
}

/// A swarm coordinated from a chat (`koyo_chat_api::swarm::Swarm`).
package struct Swarm: Decodable, Hashable, Sendable, Identifiable {
    package let id: String
    package let title: String
    package let goal: SwarmGoal?
    package let threads: [SwarmThread]
    package let members: [SwarmMember]
    package let posts: [SwarmPost]
    package let screenshots: [SwarmScreenshot]
}

/// A structured Markdown artifact written by a chat's agent (`koyo_chat_api::swarm::Artifact`).
package struct Artifact: Decodable, Hashable, Sendable, Identifiable {
    package let path: String
    package let title: String
    package let summary: String?
    package let userFacing: Bool
    package let requestFeedback: Bool
    package let content: String?

    package var id: String { path }
}
