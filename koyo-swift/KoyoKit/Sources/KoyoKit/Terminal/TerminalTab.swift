import KoyoPhone
import KoyoWire
import SwiftUI

/// A terminal shown as a tab, open on its host: its session, attached while its page shows, what
/// it's typed into through, and what the page says: the question before closing it when its
/// program is busy, its own background, and whether Compose shows. Its session starts on the last
/// screen it showed on this phone, so its page first draws what its card drew.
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

    var busy: TerminalRecord? {
        get { terminals.busy }
        set { terminals.busy = newValue }
    }

    var composing: Bool {
        get { terminals.composing }
        set { terminals.composing = newValue }
    }

    /// The session for the currently active terminal pane of this tab.
    var activeSession: TerminalSession {
        terminals.activeSession ?? session
    }

    /// The terminal's ground: its active pane's screen's, once it has one here.
    var background: RGB { activeSession.background ?? .terminalGround }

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
