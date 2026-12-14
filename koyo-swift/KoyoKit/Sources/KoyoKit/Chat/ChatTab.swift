import KoyoPhone
import KoyoWire
import Observation

/// A chat shown as a tab of the zoom space (`TabSpace`), open on its host: its session, followed
/// while its page shows; whether its composer has the keyboard, which the space puts away as it
/// zooms out; whether this phone just made it, which opens it ready to type; and whether it
/// ended, closed here or on any other device.
@MainActor
@Observable
final class ChatTab {
    let session: ChatSession
    /// Whether this phone just made it.
    let made: Bool
    /// Whether its composer has the keyboard.
    var keyboard = false
    private var closed = false

    init(phone: Phone, host: DeviceKey, thread: String, made: Bool) {
        session = ChatSession(phone: phone, host: host, thread: thread)
        self.made = made
    }

    /// Whether it's closed: here, once its host has it closed, or on any other device, as its
    /// host says.
    var ended: Bool { closed || session.view?.thread.tabOpen == false }

    /// Whether a turn of it works now, which a person can stop.
    var working: Bool { session.view?.isWorking == true }

    /// Closes it on every device, which stops it (D13).
    func close() async {
        if await session.close() { closed = true }
    }

    /// Stops following it here, as another tab is taken or the space closes: it stays as it is
    /// everywhere.
    func leave() {
        Task { await session.leave() }
    }
}
