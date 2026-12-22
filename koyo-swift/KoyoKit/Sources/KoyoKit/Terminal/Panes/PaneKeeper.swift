import KoyoPhone
import KoyoWire
import Observation

/// What the phone does to the Macs' layouts and keeps of them as its person moves through their
/// panes: the page it shows of each tab (`ShownPanes`), which no Mac is told; a pane split beside
/// the one shown, with a terminal or a chat made first on the worktree's host, and shown, in a tab
/// of the phone's own where no Mac lays the sessions out (`OwnTabs`); a pane or a tab closed, the
/// one shown after it the next, else the one before, and the close said for a few seconds with
/// what brings it back; a tab moved; a terminal moved out of its terminal group or back in it,
/// shown where it went. The Mac asks no one: a close that ends running terminals or stops chats at
/// work is asked about here first.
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

    /// What a close loses, which the person agrees to first: the terminals it ends, then, as the
    /// Mac says, the chats at work it stops.
    enum Loses: Hashable, Sendable {
        case terminals([TerminalSummary])
        case chats([String])
    }

    /// A close asked about before it's made.
    struct Closing: Hashable, Sendable {
        let tab: MacTab
        let pane: UInt64
        let whole: Bool
        let loses: Loses
    }

    private(set) var shown = ShownPanes()
    /// The tabs of sessions no Mac lays out.
    private var own = OwnTabs()
    /// The tab of a Mac's layout that showed each session last, which a session's page stays on once
    /// its pane leaves it.
    private var followed: [SessionID: MacTab] = [:]
    private(set) var closed: Closed?
    var closing: Closing?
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
    func show(_ pane: TabPane, of key: LayoutKey) {
        shown.show(pane, of: .mac(key))
    }

    /// Shows `page` of `tab`.
    func show(_ page: TabPage, of tab: SessionTab) {
        shown.show(page, of: tab)
    }

    /// Puts the info of `tab` away, so it opens on a pane next.
    func leaveInfo(of tab: SessionTab) {
        shown.leaveInfo(of: tab)
    }

    /// The tab that shows `session`: a Mac's, as the phone follows its layout; the one that showed
    /// it last there, once its pane left it; or the one the phone keeps of it.
    func tab(showing session: SessionID, in worktree: Worktree?) -> SessionTab {
        let showing = worktree.flatMap { MacTab.showing(session, in: $0, of: phone) }
        let mac = showing ?? followed[session].flatMap { MacTab.following($0, of: phone) }
        if let mac { return SessionTab(mac) }
        return SessionTab(own.tab(of: session), showing: session, on: phone)
    }

    /// `tab`'s layout is the one its page stays on once the pane of `session` leaves it.
    func stay(on tab: SessionTab, for session: SessionID) {
        if let mac = tab.mac, followed[session] != mac,
            mac.infos.values.contains(where: { $0.shows(session) })
        {
            followed[session] = mac
        }
    }

    /// Whether `session` shares the tab the phone keeps of it with others.
    func isStacked(_ session: SessionID) -> Bool {
        own.tab(of: session).panes.count { Session.open($0.session, on: phone) != nil } > 1
    }

    /// The session the header names: that of the pane shown; on the info, the chat it's about, if
    /// the tab has one; nil for a pane of none, as a page's.
    func headed(in tab: SessionTab) -> SessionID? {
        if shown.page(of: tab) == .info, let chat = tab.detailed(latest: shown.panes(of: tab)) {
            return .chat(chat)
        }
        return standing(in: tab)
    }

    /// The session on whose ground `tab` stands: that of the pane shown, or shown last beside the
    /// info; nil for a pane of none.
    func standing(in tab: SessionTab) -> SessionID? {
        tab.session(shown.pane(of: tab))
    }

    /// Opens a new session of `kind`, made in `worktree` on its host, from the `+` of `tab` with
    /// `pane` shown, and shows it: on a Mac's tab with a terminal group, a new terminal joins the
    /// group, as every new terminal does; on a Mac's tab, anything else is a split right after
    /// `pane`; on a tab the phone keeps, another pane of it, once the host lists the session.
    func add(
        _ kind: SessionKind,
        beside pane: TabPane,
        of tab: SessionTab,
        in worktree: Worktree
    ) async {
        if let mac = tab.mac {
            if case .terminal = kind, let group = mac.group {
                return await join(group, of: mac, in: worktree)
            }
            return await split(pane.pane, of: mac, with: kind, in: worktree)
        }
        guard let with = await make(kind, in: worktree) else { return }
        let new: SessionID =
            switch with {
            case .terminal(let handle):
                .terminal(TerminalKey(host: worktree.host, terminal: handle))
            case .chat(let thread): .chat(ChatKey(host: worktree.host, thread: thread))
            }
        guard let beside = tab.session(pane) else { return }
        for await listed in Observations({ [phone] in Session.open(new, on: phone) != nil })
        where listed {
            shown.show(.pane(own.add(new, beside: beside)), of: tab.key)
            return
        }
    }

    /// A new session of `kind` in `worktree` on its host; nil when making it failed, which is kept
    /// to say.
    private func make(_ kind: SessionKind, in worktree: Worktree) async -> PaneWith? {
        failure = nil
        var with: PaneWith?
        let failed: PhoneFailure? =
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
        if let failed { failure = (failed, worktree.host) }
        return with
    }

    /// A new terminal made in `worktree` on its host, which the Mac takes into the terminal group
    /// `group` of `tab` holds, shown in it once the Mac's layout brings it there.
    private func join(_ group: UInt64, of tab: MacTab, in worktree: Worktree) async {
        guard case .terminal(let handle)? = await make(.terminal, in: worktree) else { return }
        show(.grouped(group, terminal: handle), of: tab.key)
    }

    /// Splits `pane` of `tab`, a new pane on its right showing a new session of `kind` made in
    /// `worktree` on its host, and shows the new pane: Split Pane, whose terminal is a pane of its
    /// own, out of the terminal group.
    func split(
        _ pane: UInt64,
        of tab: MacTab,
        with kind: SessionKind,
        in worktree: Worktree
    ) async {
        guard let with = await make(kind, in: worktree) else { return }
        let splitAct = PaneAct.split(pane: pane, edge: .right, with: with)
        let first = await act(splitAct, on: tab.mac) { answer in
            if case .pane(let place) = answer { show(.pane(place.pane), of: tab.key) }
        }
        if case .chat = kind, case .app(let refusal)? = first?.error, refusal.code == "not_found" {
            failure = nil
            try? await Task.sleep(for: .milliseconds(200))
            await act(splitAct, on: tab.mac) { answer in
                if case .pane(let place) = answer { show(.pane(place.pane), of: tab.key) }
            }
        }
    }

    /// Closes `pane` of `tab`, or the whole tab, with its terminals, once the person `agreed` to
    /// what it loses, which is asked about instead till then: the terminals still running it ends,
    /// then the chats at work it stops, which the Mac refuses it for. The pane shown next is the one
    /// after it, else the one before. Its failure, if it failed.
    @discardableResult
    func close(
        _ pane: UInt64,
        of tab: MacTab,
        whole: Bool = false,
        agreed: Loses? = nil
    ) async -> PhoneFailure? {
        failure = nil
        let ending = tab.ending(in: whole ? nil : pane) {
            phone.listedTerminal(TerminalKey(host: tab.key.host, terminal: $0))
        }
        if agreed == nil, !ending.isEmpty {
            closing = Closing(tab: tab, pane: pane, whole: whole, loses: .terminals(ending))
            return nil
        }
        let discard = if case .chats = agreed { true } else { false }
        let act: PaneAct =
            whole ? .closeTab(pane: pane, discard: discard) : .close(pane: pane, discard: discard)
        let refused = await self.act(act, on: tab.mac) { answer in
            guard case .closed(let took) = answer else { return }
            if !whole, let next = tab.layout.shownAfterClosing(.pane(pane)) {
                show(next, of: tab.key)
            }
            say(Closed(tab: whole, reopen: took.reopen, mac: tab.mac, key: tab.key))
        }
        if case .app(let refusal)? = refused?.error, refusal.code == "chat_at_work" {
            failure = nil
            closing = Closing(tab: tab, pane: pane, whole: whole, loses: .chats(refusal.chats))
            return nil
        }
        return refused
    }

    /// Moves the terminal `move` names, of the layout of the worktree `key` names, which the Mac
    /// `mac` lays out, between its worktree's terminal group and a tab of its own, and shows it
    /// where it went, its page shown next as a split's new pane is. Its failure, if it failed.
    @discardableResult
    func move(_ move: TerminalMove, of key: LayoutKey, on mac: DeviceKey) async -> PhoneFailure? {
        failure = nil
        return await act(move.act, on: mac) { answer in
            if case .pane(let place) = answer { show(move.landed(at: place), of: key) }
        }
    }

    /// Brings back what the close said last took, where it was, and shows it.
    func undo() async {
        guard let closed, let reopen = closed.reopen else { return }
        failure = nil
        self.closed = nil
        await act(.reopen(closed: reopen), on: closed.mac) { answer in
            if case .pane(let place) = answer { show(.pane(place.pane), of: closed.key) }
        }
    }

    /// Moves `tab` `by` places along its worktree's tabs, to the left for less than 0.
    func move(_ tab: MacTab, by: Int) async {
        guard let pane = tab.layout.panes.first?.pane else { return }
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
