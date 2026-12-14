import Foundation

/// An open chat as the phone shows it: what it holds, and its rows, which name its runs, items
/// and requests by their places here.
package struct ThreadView: Decodable, Hashable, Sendable {
    package let id: String
    package let thread: ChatThread
    package let runs: [Run]
    package let items: [Item]
    package let requests: [AgentRequest]
    package let rows: [Row]

    /// Whether a run of it is working now, which a person can stop.
    package var isWorking: Bool { runs.contains(where: \.status.isLive) }

    /// How full the conversation is, as of the last run that said: what it holds and what it
    /// can, as the Mac's composer reads it (`Replica::context`).
    package var context: (held: Int, room: Int)? {
        runs.reversed().lazy.compactMap { run -> (held: Int, room: Int)? in
            guard let held = run.usage?.contextTokens, let room = run.usage?.contextWindow else {
                return nil
            }
            return (held, room)
        }.first
    }
}
