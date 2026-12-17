import KoyoWire

/// What changed while a screen transition held updates back (`Phone.holdCards`): each terminal's
/// newest screen, each chat's updates, and any project, thread, terminal-list or layout updates;
/// flushed in order once the transition finishes (`Phone.letCardsGo`).
@MainActor
final class CardHold {
    /// How many overlapping transitions currently hold updates.
    var depth = 1
    /// Each terminal's newest screen, by its terminal.
    private(set) var screens: [TerminalKey: TerminalFrame] = [:]
    /// What each chat was told, by its chat.
    private(set) var chats: [ChatKey: HeldChat] = [:]
    /// The latest pool projects list received during the hold, if any.
    private(set) var projects: [Project]?
    /// Each host's latest thread list received during the hold.
    private(set) var threads: [DeviceKey: [ThreadSummary]] = [:]
    /// Each host's latest terminal list received during the hold.
    private(set) var terminalLists: [DeviceKey: [TerminalSummary]] = [:]
    /// Each worktree's latest layout received during the hold (`nil` value means cleared).
    private(set) var layouts: [LayoutKey: MacLayout?] = [:]

    /// Keeps `frame`, its terminal's newest screen.
    func hold(_ frame: TerminalFrame) {
        screens[frame.key] = frame
    }

    /// Keeps `projects`, the newest pool project list.
    func hold(_ projects: [Project]) {
        self.projects = projects
    }

    /// Keeps `listed`, `host`'s newest thread list.
    func hold(threads listed: [ThreadSummary], on host: DeviceKey) {
        threads[host] = listed
    }

    /// Keeps `listed`, `host`'s newest terminal list, pruning held screens for closed terminals.
    func hold(terminals listed: [TerminalSummary], on host: DeviceKey) {
        terminalLists[host] = listed
        guard !screens.isEmpty else { return }
        let kept = Set(listed.map { TerminalKey(host: host, terminal: $0.record.handle) })
        screens = screens.filter { $0.key.host != host || kept.contains($0.key) }
    }

    /// Keeps `layout` for `key`.
    func hold(_ layout: MacLayout?, for key: LayoutKey) {
        layouts[key] = layout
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

/// What a chat was told while a transition held updates: the last layout of it, if one came, and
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
