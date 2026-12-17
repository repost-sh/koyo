import Foundation

/// A terminal on a host, as its daemon lists it.
package struct TerminalRecord: Decodable, Hashable, Sendable, Identifiable {
    package struct Place: Decodable, Hashable, Sendable {
        package let path: String
    }

    /// A chat hosted in a provider's CLI inside this terminal.
    package struct CliChat: Decodable, Hashable, Sendable {
        package let provider: Provider
        package let id: String
    }

    /// How its program stands, as the daemon says.
    package let status: TerminalStatus
    /// Why it stands so: `prompt` when the shell waits at its prompt.
    package let statusReason: String
    package let handle: String
    package let worktree: Place?
    package let name: String
    package let title: String?
    package let cwd: String
    /// The CLI chat this terminal runs, if any.
    package let chat: CliChat?

    package init(
        status: TerminalStatus,
        statusReason: String,
        handle: String,
        worktree: Place?,
        name: String,
        title: String?,
        cwd: String,
        chat: CliChat? = nil
    ) {
        self.status = status
        self.statusReason = statusReason
        self.handle = handle
        self.worktree = worktree
        self.name = name
        self.title = title
        self.cwd = cwd
        self.chat = chat
    }

    package var id: String { handle }

    private enum CodingKeys: String, CodingKey {
        case status, handle, worktree, name, title, cwd, chat
        case statusReason = "status_reason"
    }

    /// What it shows as: what its program titled it, else its name.
    package var shown: String {
        if let title, !title.isEmpty { return title }
        return name
    }
}

/// How a terminal's program stands, as its daemon says (`Status`).
package enum TerminalStatus: Hashable, Sendable, Decodable {
    case running
    case idle
    case needsInput
    case exited
    case unknown
    /// A word this build doesn't know, which a newer daemon may say.
    case other(String)

    package init(from decoder: any Decoder) throws {
        let word = try decoder.singleValueContainer().decode(String.self)
        self =
            switch word {
            case "running": .running
            case "idle": .idle
            case "needs_input": .needsInput
            case "exited": .exited
            case "unknown": .unknown
            default: .other(word)
            }
    }
}

/// A terminal in a list (`ListedTerminal`): its record, the last of its screen, and what goes on
/// in it.
package struct TerminalSummary: Decodable, Hashable, Sendable {
    package let record: TerminalRecord
    package let preview: String
    package let activity: Activity

    package init(record: TerminalRecord, preview: String, activity: Activity = Activity()) {
        self.record = record
        self.preview = preview
        self.activity = activity
    }
}

extension TerminalRecord {
    /// Whether closing it ends something running, as the Mac decides before it asks
    /// (`terminals/stop.rs`): not once its program exited, nor while its shell waits at its
    /// prompt.
    package var busy: Bool {
        switch status {
        case .exited: false
        case .idle: statusReason != "prompt"
        case .running, .needsInput, .unknown, .other: true
        }
    }

}
