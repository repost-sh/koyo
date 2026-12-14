import SwiftUI

extension TerminalRecord {
    /// Whether closing it ends something running, as the Mac decides before it asks
    /// (`terminals/stop.rs`): not once its program exited, nor while its shell waits at its
    /// prompt.
    var busy: Bool {
        switch status {
        case "exited": false
        case "idle": statusReason != "prompt"
        default: true
        }
    }

    /// What its program is doing, as the Mac's question says it: the daemon's word for its
    /// status (`Status::words`), then why it stands so.
    var doing: String {
        let words =
            switch status {
            case "running": "running"
            case "idle": "idle"
            case "needs_input": "needs input"
            case "exited": "exited"
            default: "starting"
            }
        return statusReason.isEmpty ? words : "\(words), \(statusReason)"
    }
}

extension RGB {
    var color: Color {
        Color(red: Double(red) / 255, green: Double(green) / 255, blue: Double(blue) / 255)
    }

    /// Whether it's dark enough that light words read on it.
    var isDark: Bool {
        (0.299 * Double(red) + 0.587 * Double(green) + 0.114 * Double(blue)) / 255 < 0.5
    }
}
