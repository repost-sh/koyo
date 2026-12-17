import Foundation

/// An open chat as the phone shows it: what it holds, and its rows, which name its runs, items
/// and requests by their places here.
package struct ThreadView: Decodable, Hashable, Sendable {
    package let id: String
    package let thread: ChatThread
    /// What's at work for it, its turn and what runs beside it.
    package let work: Work
    /// What its info page shows of it.
    package let info: ChatInfo
    package let runs: [Run]
    package let items: [Item]
    package let requests: [AgentRequest]
    package let rows: [Row]

    /// Whether a run of it is working now, which a person can stop.
    package var isWorking: Bool { runs.contains(where: \.status.isLive) }
}
