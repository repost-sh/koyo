import KoyoWire

/// What changed under the cards while they held still (`Phone.holdCards`): each terminal's newest
/// screen, and what each chat but the one followed up close, which goes on changing, was told;
/// shown once they're let go.
struct CardHold {
    /// The chat followed up close, whose changes show as they come.
    let following: ChatKey?
    /// Each terminal's newest screen, by its terminal.
    private(set) var screens: [TerminalKey: TerminalFrame] = [:]
    /// What each chat was told, by its chat.
    private(set) var chats: [ChatKey: HeldChat] = [:]

    init(following: ChatKey?) {
        self.following = following
    }

    /// Whether a change to the chat `key` waits.
    func holds(_ key: ChatKey) -> Bool {
        key != following
    }

    /// Keeps `frame`, its terminal's newest screen.
    mutating func hold(_ frame: TerminalFrame) {
        screens[frame.key] = frame
    }

    /// Forgets the screens of `host`'s terminals other than `kept`.
    mutating func forget(on host: DeviceKey, besides kept: Set<TerminalKey>) {
        screens = screens.filter { $0.key.host != host || kept.contains($0.key) }
    }

    /// Forgets the screen of the terminal `key`, closed.
    mutating func forget(_ key: TerminalKey) {
        screens[key] = nil
    }

    /// Keeps `view`, the chat `key` as the core laid it out now, in place of what it was told
    /// before.
    mutating func hold(_ view: ThreadView, of key: ChatKey) {
        chats[key] = HeldChat(view: view)
    }

    /// Keeps `grown`, what streamed into an item of the chat `key` after what it was told before.
    mutating func hold(_ grown: Appended, of key: ChatKey) {
        chats[key, default: HeldChat()].appended.append(grown)
    }
}

/// What a chat was told while the cards held still: the last layout of it, if one came, and
/// what streamed into its items since, in order.
struct HeldChat {
    var view: ThreadView?
    var appended: [Appended] = []

    /// Tells `session` what was held, in the order it came.
    @MainActor
    func show(in session: ChatSession) {
        if let view { session.show(view) }
        for grown in appended { session.append(grown) }
    }
}
