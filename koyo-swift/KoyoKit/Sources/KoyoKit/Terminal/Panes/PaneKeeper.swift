import KoyoPhone
import KoyoWire
import Observation

/// What the phone does to the Macs' layouts and keeps of them as its person moves through their
/// panes: the pane it shows of each tab (`ShownPanes`), which no Mac is told; a pane split beside
/// the one shown, with a terminal or a chat made first on the worktree's host, and shown; a pane
/// or a tab closed, the one shown after it the next, else the one before, and the close said for
/// a few seconds with what brings it back; a tab moved. The Mac asks no one: a close that would
/// stop chats at work is asked here first, then closed discarding them.
@MainActor
@Observable
final class PaneKeeper {
    /// What a close took, said while its toast shows: whether it was a whole tab, and what
    /// brings it back, if the Mac keeps it.
    struct Closed: Hashable, Sendable {
        let tab: Bool
        let reopen: UInt64?
        let mac: DeviceKey
        let key: LayoutKey
    }

    /// A close the Mac refused for the chats at work it would stop, asked about before closing
    /// them too.
    struct AtWork: Hashable, Sendable {
        let tab: MacTab
        let pane: UInt64
        let whole: Bool
        let chats: [String]
    }

    private(set) var shown = ShownPanes()
    private(set) var closed: Closed?
    var atWork: AtWork?
    /// What asking a Mac last failed with, and the Mac.
    private(set) var failure: (said: PhoneFailure, mac: DeviceKey)?

    @ObservationIgnored private let phone: Phone
    @ObservationIgnored private var saying: Task<Void, Never>?

    /// How long a close is said for, with what brings it back.
    private static var said: Duration { .seconds(5) }

    init(phone: Phone) {
        self.phone = phone
    }

    /// Shows `pane` of a tab of the worktree `key` names.
    func show(_ pane: UInt64, of key: LayoutKey) {
        shown.show(pane, of: key)
    }

    /// Splits `pane` of `tab`, a new pane on its right showing a new session of `kind` made in
    /// `worktree` on its host, and shows the new pane.
    func split(_ pane: UInt64, of tab: MacTab, with kind: SessionKind, in worktree: Worktree) async
    {
        failure = nil
        var with: PaneWith?
        let made: PhoneFailure? =
            switch kind {
            case .terminal:
                await phone.perform(.openTerminal(host: worktree.host, worktree: worktree.path)) {
                    if case .terminal(let record) = $0 { with = .terminal(record.handle) }
                }
            case .chat:
                await phone.perform(.createThread(host: worktree.host, cwd: worktree.path)) {
                    if case .thread(let thread) = $0 { with = .chat(thread.id) }
                }
            }
        if let made {
            failure = (made, worktree.host)
            return
        }
        guard let with else { return }
        let splitAct = PaneAct.split(pane: pane, edge: .right, with: with)
        let first = await act(splitAct, on: tab.mac) { answer in
            if case .pane(let place) = answer { show(place.pane, of: tab.key) }
        }
        if case .chat = kind, case .app(let refusal)? = first?.error, refusal.code == "not_found" {
            failure = nil
            try? await Task.sleep(for: .milliseconds(200))
            await act(splitAct, on: tab.mac) { answer in
                if case .pane(let place) = answer { show(place.pane, of: tab.key) }
            }
        }
    }

    /// Closes `pane` of `tab`, or the whole tab, discarding the chats at work it stops once its
    /// person said so; the pane shown next is the one after it, else the one before.
    func close(_ pane: UInt64, of tab: MacTab, whole: Bool = false, discard: Bool = false) async {
        failure = nil
        let closing: PaneAct =
            whole ? .closeTab(pane: pane, discard: discard) : .close(pane: pane, discard: discard)
        let refused = await act(closing, on: tab.mac) { answer in
            guard case .closed(let took) = answer else { return }
            if !whole, let next = tab.layout.shownAfterClosing(pane) { show(next, of: tab.key) }
            say(Closed(tab: whole, reopen: took.reopen, mac: tab.mac, key: tab.key))
        }
        if case .app(let refusal)? = refused?.error, refusal.code == "chat_at_work" {
            failure = nil
            atWork = AtWork(tab: tab, pane: pane, whole: whole, chats: refusal.chats)
        }
    }

    /// Brings back what the close said last took, where it was, and shows it.
    func undo() async {
        guard let closed, let reopen = closed.reopen else { return }
        failure = nil
        self.closed = nil
        await act(.reopen(closed: reopen), on: closed.mac) { answer in
            if case .pane(let place) = answer { show(place.pane, of: closed.key) }
        }
    }

    /// Moves `tab` `by` places along its worktree's tabs, to the left for less than 0.
    func move(_ tab: MacTab, by: Int) async {
        guard let pane = tab.panes.first?.pane else { return }
        failure = nil
        await act(.moveTab(pane: pane, to: tab.place + by), on: tab.mac)
    }

    /// Asks the Mac `mac` to do `act` and hands `use` its answer; its failure, kept to say, if it
    /// failed.
    @discardableResult
    private func act(
        _ act: PaneAct,
        on mac: DeviceKey,
        then use: (Answer) -> Void = { _ in }
    ) async -> PhoneFailure? {
        let failed = await phone.perform(.pane(host: mac, act: act)) { use($0) }
        if let failed { failure = (failed, mac) }
        return failed
    }

    /// Says `closed` for a few seconds, in place of what was said before.
    private func say(_ closed: Closed) {
        self.closed = closed
        saying?.cancel()
        saying = Task { [weak self] in
            try? await Task.sleep(for: Self.said)
            guard !Task.isCancelled, let self, self.closed == closed else { return }
            self.closed = nil
        }
    }
}
