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

}
