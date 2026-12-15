import KoyoPhone
import KoyoWire
import Observation

/// A chat shown as a tab of the zoom space (`TabSpace`), open on its host: its session, which its
/// page follows while it shows; whether its composer has the keyboard, which the space puts away as it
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
        session = phone.chat(ChatKey(host: host, thread: thread))
        self.made = made
    }

    /// The chat `session` follows, as a card shows its page: not just made here.
    init(session: ChatSession) {
        self.session = session
        made = false
    }

    /// Whether it's closed: here, once its host has it closed, or on any other device, as its
    /// host says.
    var ended: Bool { closed || session.thread?.tabOpen == false }

    /// Whether a turn of it works now, which a person can stop.
    var working: Bool { session.isWorking }

    /// Closes it on every device, which stops it (D13).
    func close() async {
        if await session.close() { closed = true }
    }
}
