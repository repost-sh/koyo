import SwiftUI

extension TerminalRecord {
    /// Whether closing it ends something running, as the Mac decides before it asks
    /// (`terminals/stop.rs`): not once its program exited, nor while its shell waits at its
    /// prompt.
    var busy: Bool {
        switch status {
        case .exited: false
        case .idle: statusReason != "prompt"
        case .running, .needsInput, .unknown, .other: true
        }
    }

    /// What its program is doing, as the Mac's question says it: the daemon's word for its
    /// status (`Status::words`), then why it stands so.
    var doing: String {
        let words =
            switch status {
            case .running: "running"
            case .idle: "idle"
            case .needsInput: "needs input"
            case .exited: "exited"
            case .unknown, .other: "starting"
            }
        return statusReason.isEmpty ? words : "\(words), \(statusReason)"
    }
}
