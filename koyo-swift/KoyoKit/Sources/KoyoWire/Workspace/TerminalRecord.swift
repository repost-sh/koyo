import Foundation

/// A terminal on a host, as its daemon lists it.
package struct TerminalRecord: Decodable, Hashable, Sendable, Identifiable {
    /// A chat hosted in a provider's CLI inside this terminal.
    package struct CliChat: Decodable, Hashable, Sendable {
        package let provider: Provider
        package let id: String
    }

    /// How its program stands, as the daemon says.
    package let status: TerminalStatus
    /// Why it stands so, in words for a person: `prompt`, `command running`.
    package let statusReason: String
    package let handle: String
    package let cwd: String
    /// The CLI chat this terminal runs, if any.
    package let chat: CliChat?

    package init(
        status: TerminalStatus,
        statusReason: String,
        handle: String,
        cwd: String,
        chat: CliChat? = nil
    ) {
        self.status = status
        self.statusReason = statusReason
        self.handle = handle
        self.cwd = cwd
        self.chat = chat
    }

    package var id: String { handle }

    private enum CodingKeys: String, CodingKey {
        case status, handle, cwd, chat
        case statusReason = "status_reason"
    }
}

/// How a terminal's program stands, as its daemon says (`Status`).
package enum TerminalStatus: Hashable, Sendable, Decodable {
    case running
    /// Its shell is at its prompt, as the shell's marks say.
    case prompt
    /// Its program, which makes no marks, has written nothing for a while.
    case quiet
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
            case "prompt": .prompt
            case "quiet": .quiet
            case "needs_input": .needsInput
            case "exited": .exited
            case "unknown": .unknown
            default: .other(word)
            }
    }
}

/// A terminal in a list (`ListedTerminal`): its record, what goes on in it, and what it's called
/// wherever it's shown, as the core says (`TerminalRecord::display_title`).
package struct TerminalSummary: Decodable, Hashable, Sendable {
    package let record: TerminalRecord
    package let activity: Activity
    package let title: String

    package init(record: TerminalRecord, title: String, activity: Activity = Activity()) {
        self.record = record
        self.title = title
        self.activity = activity
    }
}

extension TerminalRecord {
    /// Whether closing it ends something running, as the Mac decides before it asks
    /// (`terminals/stop.rs`): not once its program exited, nor while its shell waits at its
    /// prompt.
    package var busy: Bool {
        switch status {
        case .exited, .prompt: false
        case .quiet, .running, .needsInput, .unknown, .other: true
        }
    }

    /// Whether its program hasn't ended, which closing a terminal group ends whatever it does, as
    /// the Mac decides before it asks about one of a group's terminals (`terminals/stop.rs`).
    package var running: Bool {
        status != .exited
    }
}
