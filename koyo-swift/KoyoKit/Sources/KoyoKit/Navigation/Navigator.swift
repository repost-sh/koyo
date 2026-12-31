import KoyoPhone
import KoyoWire
import Observation

/// Where the app is: the sessions open on the navigation stack over the home's list (`stack`),
/// each with its tab (`OpenTab`); the pane shown of each tab of the Macs' layouts (`panes`); what
/// the home keeps, the host shown, one picked or every host, the filter, the space
/// the list shows, and the repositories and worktrees folded away; and whether Settings or a
/// host's code shows. A session opened is pushed over what shows, and a worktree picked in a
/// session's header opens its first session in place of the one shown, as a terminal moved to
/// another tab of a Mac's layout does. New chats and terminals are made here, then opened.
@MainActor
@Observable
final class Navigator {
    /// The sessions open over the home's list, the one shown last, each pushed on its screen
    /// (`SessionScreen`).
    var stack: [Route] = [] {
        didSet { pruneStackTabs() }
    }
    /// The tab of each session on `stack`, made once as it's pushed, so its screen drawn again
    /// never follows its session twice, and let go as it leaves.
    @ObservationIgnored private var stackTabs: [Route: OpenTab] = [:]
    /// What the phone does to the Macs' layouts, and the pane it shows of each of their tabs.
    let panes: PaneKeeper
    /// The host the person picked; nil for every host. The core is told, and lists the home for
    /// it, in that host's spaces while it's a Mac that has any: the list narrows to it once that
    /// home comes (`Directory`).
    var host: DeviceKey? {
        didSet {
            if host != oldValue { phone.pickHost(host) }
        }
    }
    /// What the home keeps of the sessions.
    var shown = Directory.Shown.all
    /// The worktrees whose sessions are folded away in the list, by id.
    var folded: Set<String> = []
    /// The repositories whose worktrees are folded away in the list, by key.
    var foldedRepos: Set<Project.Key> = []
    /// The page of the list the person swiped to, a Mac's space; nil until they do, when the
    /// list shows the space the Mac shows.
    var space: Directory.Page.Key?
    /// Whether Settings shows, over everything, and the code of a host to add.
    var settings = false
    var joining = false
    /// New Worktree or Delete Worktree, over the home.
    var worktree: WorktreeSheet?

    @ObservationIgnored private let phone: Phone
    /// The worktree this phone made in Cloud, by its id, whose container is still being made: a
    /// chat opens in it once it runs.
    @ObservationIgnored private var awaited: String?

    init(phone: Phone) {
        self.phone = phone
        panes = PaneKeeper(phone: phone)
    }

    /// The sessions the home lists: those it keeps, on the host the home was listed for.
    var directory: Directory {
        Directory(phone, shown: shown)
    }

    /// Pushes `route`'s session onto the navigation stack at once, its tab made first so it
    /// catches up with its session before the push's transition starts.
    func open(_ route: Route) {
        guard stack.last != route else { return }
        _ = stackTab(for: route)
        stack.append(route)
    }

    /// Opens the first session of `place`, a worktree picked in a session's header, in the order
    /// the directory lists its sessions, in place of the session shown.
    func open(firstOf place: Directory.Place) {
        guard let route = place.sessions.first?.route, let shown = stack.indices.last,
            stack[shown] != route
        else { return }
        _ = stackTab(for: route)
        stack[shown] = route
    }

    /// Moves the terminal `move` names, of `tab`, between its worktree's terminal group and a tab
    /// of its own, and follows it there: the screen shown shows it in its tab, in place of the
    /// session it showed when that's another.
    func move(_ move: TerminalMove, of tab: MacTab) async {
        let moved = SessionID.terminal(TerminalKey(host: tab.key.host, terminal: move.terminal))
        guard await panes.move(move, of: tab.key, on: tab.mac) == nil,
            let shown = stack.indices.last,
            stack[shown].session != moved, let route = Session.open(moved, on: phone)?.route
        else { return }
        _ = stackTab(for: route)
        stack[shown] = route
    }

    /// Pops `route` and anything pushed above it from the navigation stack.
    func pop(_ route: Route) {
        guard let index = stack.lastIndex(of: route) else { return }
        stack.removeSubrange(index...)
    }

    /// Pops the screen showing `session` and anything pushed above it from the navigation stack.
    func pop(session: SessionID) {
        guard let index = stack.lastIndex(where: { $0.session == session }) else { return }
        stack.removeSubrange(index...)
    }

    /// The tab of `route`'s session while it's on the stack; nil once it's popped.
    func existingStackTab(for route: Route) -> OpenTab? {
        stackTabs[route]
    }

    /// The tab of `route`'s session, made once while it's on the stack.
    private func stackTab(for route: Route) -> OpenTab {
        if let existing = stackTabs[route] {
            return existing
        }
        let made = OpenTab(route, phone: phone)
        stackTabs[route] = made
        return made
    }

    /// Lets go of the tab of each session no longer on the stack.
    private func pruneStackTabs() {
        let active = Set(stack)
        for (route, tab) in stackTabs where !active.contains(route) {
            tab.putAway()
            tab.letGo()
            stackTabs.removeValue(forKey: route)
        }
    }

    /// Opens a chat in `made`, a worktree this phone made, once it's ready, as the Mac does: at
    /// once for a folder, else once the pool's list says its container runs. Its failure, if
    /// opening one failed.
    func openChat(inMade made: Worktree) async -> PhoneFailure? {
        guard made.ready else {
            awaited = made.id
            return nil
        }
        return await makeChat(in: made)
    }

    /// The home's worktrees as they are now: a chat opens in the worktree awaited once its container
    /// runs, and one whose making failed is awaited no more, its row saying why. The host and the failure of
    /// opening one, if one was opened.
    func listed(_ worktrees: HomeWorktrees) async -> (host: DeviceKey, failure: PhoneFailure?)? {
        guard let awaited, let made = worktrees.worktree(id: awaited) else { return nil }
        switch made.container {
        case .working?:
            return nil
        case .failed?:
            self.awaited = nil
            return nil
        case .running?, nil:
            self.awaited = nil
            return (made.host, await makeChat(in: made))
        }
    }

    /// New Worktree of `project`, its branches read on the host of `checkout`, its main checkout.
    func newWorktree(of project: Project, from checkout: Worktree) {
        worktree = .new(NewWorktreeAsk(phone: phone, project: project, checkout: checkout))
    }

    /// Delete Worktree of `doomed`, a worktree of the project whose main checkout on its host is
    /// `checkout`.
    func deleteWorktree(_ doomed: Worktree, of checkout: Worktree) {
        worktree = .delete(DeleteWorktreeAsk(phone: phone, worktree: doomed, checkout: checkout))
    }

    /// A new session of `kind` in `worktree`, opened. Its failure, if it failed.
    func make(_ kind: SessionKind, in worktree: Worktree) async -> PhoneFailure? {
        switch kind {
        case .terminal: await makeTerminal(in: worktree)
        case .chat: await makeChat(in: worktree)
        }
    }

    /// A new terminal running its host's shell in `worktree`, opened attached. Its failure, if
    /// it failed.
    func makeTerminal(in worktree: Worktree) async -> PhoneFailure? {
        await phone.perform(.openTerminal(host: worktree.host, worktree: worktree.path)) { answer in
            if case .terminal(let record) = answer { open(.terminal(worktree.host, record)) }
        }
    }

    /// A new chat working in `worktree`, on its host, opened ready to type. Its failure, if it
    /// failed.
    func makeChat(in worktree: Worktree) async -> PhoneFailure? {
        await phone.perform(.createThread(host: worktree.host, cwd: worktree.path)) { answer in
            guard case .thread(let made) = answer else { return }
            open(.chat(worktree.host, ChatRef(id: made.id, made: true)))
        }
    }

    /// Forks the chat `key` into a new branched conversation on its host and opens it.
    func forkChat(_ key: ChatKey) async -> PhoneFailure? {
        await phone.perform(.forkThread(host: key.host, thread: key.thread)) { answer in
            guard case .thread(let forked) = answer else { return }
            open(.chat(key.host, ChatRef(id: forked.id, made: true)))
        }
    }
}

/// New Worktree or Delete Worktree, showing over the home.
enum WorktreeSheet: Identifiable {
    case new(NewWorktreeAsk)
    case delete(DeleteWorktreeAsk)

    var id: ObjectIdentifier {
        switch self {
        case .new(let ask): ObjectIdentifier(ask)
        case .delete(let ask): ObjectIdentifier(ask)
        }
    }
}
