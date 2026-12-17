import KoyoPhone
import KoyoWire
import SwiftUI

/// A terminal shown as a tab, open on its host: its session, attached while its page shows, and the
/// terminals in the panes of its tab, its own among them, with what they're typed into through. Its
/// session starts on the last screen it showed on this phone, so its page first draws what its card
/// drew.
@MainActor
@Observable
final class TerminalTab {
    let record: TerminalRecord
    let session: TerminalSession
    let terminals: PaneTerminals

    init(phone: Phone, host: DeviceKey, record: TerminalRecord) {
        self.record = record
        let key = TerminalKey(host: host, terminal: record.handle)
        let terminals = PaneTerminals(phone: phone, primary: key)
        self.terminals = terminals
        session = terminals.session(for: key)
    }

    var input: TerminalInput { terminals.input }

    /// Detaches all live and watched sessions held by this tab when leaving the page.
    func letGo() {
        terminals.letGo()
    }

    /// Asks first when its program is busy, as it stands on the host now; else closes it on
    /// every device, and its session ends.
    func askToClose() async {
        await terminals.askToClose()
    }
}
