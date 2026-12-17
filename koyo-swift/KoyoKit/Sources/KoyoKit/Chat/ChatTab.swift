import KoyoPhone
import KoyoWire
import Observation

/// A chat shown as a tab of the zoom space (`TabSpace`), open on its host: its session, which its
/// page follows while it shows; whether this phone just made it, which opens it ready to type; and
/// whether it ended, closed here or on any other device.
@MainActor
@Observable
final class ChatTab {
    let session: ChatSession
    /// The terminals in panes beside it, while it's split with any.
    let terminals: PaneTerminals
    /// Whether this phone just made it, cleared once it has taken the keyboard or been put away.
    var made: Bool
    private var closed = false
    @ObservationIgnored private var retainedFollow = false

    init(phone: Phone, host: DeviceKey, thread: String, made: Bool) {
        session = phone.chat(ChatKey(host: host, thread: thread))
        terminals = PaneTerminals(phone: phone)
        self.made = made
        retainedFollow = true
        session.open()
    }

    /// The chat `session` follows, as a pane beside others shows its page: not just made here.
    init(phone: Phone, session: ChatSession) {
        self.session = session
        terminals = PaneTerminals(phone: phone)
        made = false
    }

    /// Whether it's closed: here, once its host has it closed, or on any other device, as its
    /// host says.
    var ended: Bool { closed || session.thread?.tabOpen == false }

    /// Whether a turn of it works now, which a person can stop.
    var working: Bool { session.isWorking }

    /// Clears pending auto-focus and puts away any split terminal's keyboard when leaving focus.
    func putAway() {
        if made { made = false }
        terminals.input.putAway()
    }

    /// Restores a split terminal's keyboard when returning from the overview.
    func bringBack() {
        terminals.input.bringBack()
    }

    /// Detaches any sibling terminals watched for this chat's split tab and releases its chat hold.
    func letGo() {
        terminals.letGo()
        if retainedFollow {
            retainedFollow = false
            session.leave()
        }
    }

    /// Closes it on every device, which stops it (D13).
    func close() async {
        if await session.close() { closed = true }
    }
}
