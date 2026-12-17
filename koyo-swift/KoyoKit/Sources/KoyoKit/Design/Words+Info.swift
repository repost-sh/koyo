import Foundation
import KoyoWire

/// What a tab's info says, as the Mac's details card says it (`chat/view/details.rs`).
extension Words {
    static let info = "Info"
    static let noInfo = "Nothing to show yet"
    static let mainCheckout = "Main checkout"
    static let subagents = "Subagents"
    static let context = "Context"
    static let progress = "Progress"
    /// What a line that opens to more says aloud of how it stands.
    static let opened = "Expanded"
    static let closed = "Collapsed"
    static let waitingOnYou = "Waiting on you"

    /// The line that opens the subagents done with.
    static func previousAgents(_ count: Int) -> String {
        "Previous agents · \(count)"
    }

    /// A length of time as the plan says it: "30s", "8m", "1h 05m".
    static func span(_ length: TimeInterval) -> String {
        let seconds = max(0, Int(length))
        let minutes = seconds / 60
        if minutes < 1 { return "\(seconds)s" }
        if minutes < 60 { return "\(minutes)m" }
        let past = minutes % 60
        return "\(minutes / 60)h \(past < 10 ? "0" : "")\(past)m"
    }

    static func planLastUpdated(_ ago: TimeInterval) -> String {
        "Plan last updated \(span(ago)) ago"
    }

    /// What a step's mark says aloud, `working` while its chat is at work: nothing runs a step
    /// the plan says runs while it isn't.
    static func status(_ status: Plan.Status, working: Bool) -> String {
        switch status {
        case .pending: "Not started"
        case .running: working ? "Running" : "Paused"
        case .done: "Done"
        case .blocked: waitingOnYou
        case .skipped: "Skipped"
        }
    }
}
