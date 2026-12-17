import Foundation

/// An open chat as the phone shows it: what it holds, and its rows, which name its runs, items
/// and requests by their places here.
package struct ThreadView: Decodable, Hashable, Sendable {
    package let id: String
    package let thread: ChatThread
    /// What's at work for it, its turn and what runs beside it.
    package let work: Work
    package let runs: [Run]
    package let items: [Item]
    package let requests: [AgentRequest]
    package let rows: [Row]

    /// Whether a run of it is working now, which a person can stop.
    package var isWorking: Bool { runs.contains(where: \.status.isLive) }

    /// How full the conversation is, as of the last run that said, as the Mac's composer reads
    /// it (`Replica::context`).
    package var context: ContextFill? {
        runs.reversed().lazy.compactMap { run -> ContextFill? in
            guard let held = run.usage?.contextTokens, let room = run.usage?.contextWindow else {
                return nil
            }
            return ContextFill(held: held, room: room)
        }.first
    }
}

/// How full a chat's conversation is: what it holds and what it can, in tokens.
package struct ContextFill: Hashable, Sendable {
    package let held: Int
    package let room: Int
}
