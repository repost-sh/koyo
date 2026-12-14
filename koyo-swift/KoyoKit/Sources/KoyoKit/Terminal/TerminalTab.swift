import KoyoPhone
import KoyoWire
import SwiftUI

/// A terminal shown as a tab, open on its host: its session, attached while its page shows, what
/// it's typed into through, and what the page says: what failed, the question before closing it
/// when its program is busy, its own background, and whether Compose shows. Its session starts on
/// the last screen it showed on this phone, so its page first draws what its card drew.
@MainActor
@Observable
final class TerminalTab {
    let record: TerminalRecord
    let session: TerminalSession
    let input = TerminalInput()
    var failure: PhoneFailure?
    /// The terminal as it stands now, while the Mac's question before closing it is asked.
    var busy: TerminalRecord?
    /// The terminal's ground: its screen's, once it has one here.
    var background: RGB
    var composing = false

    @ObservationIgnored private let phone: Phone

    init(phone: Phone, host: DeviceKey, record: TerminalRecord) {
        self.phone = phone
        self.record = record
        let key = TerminalKey(host: host, terminal: record.handle)
        session = TerminalSession(
            phone: phone,
            host: host,
            terminal: record.handle,
            showing: phone.screens[key]
        )
        background = session.frame?.background ?? .terminalGround
        session.backgroundChanged = { [weak self] in self?.background = $0 }
    }

    /// Asks first when its program is busy, as it stands on the host now; else closes it on
    /// every device, and its session ends.
    func askToClose() async {
        let failed = await phone.perform(.terminals(host: session.key.host, worktree: nil)) {
            answer in
            guard case .terminals(let listed) = answer else { return }
            let now = listed.map(\.record).first { $0.handle == record.handle }
            if let now, now.busy {
                busy = now
            } else {
                await session.close()
            }
        }
        if let failed { failure = failed }
    }
}
