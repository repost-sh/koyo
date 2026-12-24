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
    /// What its composer says of the messages its queue holds for a person to let go or take
    /// off, after a stop, a failure or a restart of its host, as the Mac's says it; nil while it
    /// holds none.
    package let held: String?
    package let runs: [Run]
    package let items: [Item]
    package let requests: [AgentRequest]
    package let rows: [Row]

    /// Whether a run of it is working now, which a person can stop.
    package var isWorking: Bool { runs.contains(where: \.status.isLive) }

    /// Every picture it holds, in the order its timeline shows them, as the Mac goes through them
    /// (`koyo_chat_api::pictures`): its items', then those of the messages that wait their turn.
    package var pictures: [Attachment] {
        let waiting = runs.filter { $0.status == .queued }.flatMap(\.prompt.attachments)
        return items.flatMap(\.pictures) + waiting.filter(\.isPicture)
    }
}
