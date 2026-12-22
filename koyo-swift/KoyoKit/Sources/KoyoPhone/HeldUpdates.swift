import KoyoWire

/// What changed while a swipe between a tab's panes held updates back (`Phone.holdUpdates`): each
/// terminal's newest screen, each chat's updates, the newest home, and each worktree's newest
/// layout; flushed in order once the swipe lands (`Phone.letUpdatesGo`).
@MainActor
final class HeldUpdates {
    /// How many overlapping swipes currently hold updates.
    var depth = 1
    /// Each terminal's newest screen, by its terminal.
    private(set) var screens: [TerminalKey: TerminalFrame] = [:]
    /// What each chat was told, by its chat.
    private(set) var chats: [ChatKey: HeldChat] = [:]
    /// The newest home received during the hold, if any.
    private(set) var home: Home?
    /// Each worktree's latest layout received during the hold, nil for one standing alone.
    private(set) var layouts: [LayoutKey: MacLayout?] = [:]

    /// Keeps `frame`, its terminal's newest screen.
    func hold(_ frame: TerminalFrame) {
        screens[frame.key] = frame
    }

    /// Keeps `home`, the newest, holding back the screens of the terminals it no longer lists on
    /// the hosts whose terminals it heard.
    func hold(_ home: Home) {
        self.home = home
        guard !screens.isEmpty else { return }
        let listed = HomeSessions(home)
        screens = screens.filter { !listed.lacks($0.key) }
    }

    /// Keeps `layout` for `key`.
    func hold(_ layout: MacLayout?, for key: LayoutKey) {
        layouts.updateValue(layout, forKey: key)
    }

    /// Forgets the screen of the terminal `key`, closed.
    func forget(_ key: TerminalKey) {
        screens[key] = nil
    }

    /// Keeps `view`, the chat `key` as the core laid it out now, in place of what it was told
    /// before.
    func hold(_ view: ThreadView, of key: ChatKey) {
        chats[key] = HeldChat(view: view)
    }

    /// Keeps `grown`, coalescing consecutive deltas for the same item so flushing replays once.
    func hold(_ grown: Appended, of key: ChatKey) {
        var held = chats[key] ?? HeldChat()
        if let last = held.appended.last, last.item == grown.item {
            held.appended[held.appended.count - 1] = Appended(
                host: last.host,
                thread: last.thread,
                item: last.item,
                text: last.text + grown.text
            )
        } else {
            held.appended.append(grown)
        }
        chats[key] = held
    }
}

/// What a chat was told while a swipe held updates: the last layout of it, if one came, and what
/// streamed into its items since, in order.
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
