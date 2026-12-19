import KoyoPhone
import KoyoWire
import Observation

/// Where the app is: the sessions open on the navigation stack over the home's list (`stack`),
/// each with its tab (`OpenTab`); the pane shown of each tab of the Macs' layouts (`panes`); what
/// the home keeps, the host shown, one picked or every host, the filter and the search, the space
/// the list shows, and the repositories and worktrees folded away; and whether Settings or a
/// host's code shows. A session opened is pushed over what shows, and a worktree picked in a
/// session's header opens its first session in place of the one shown. New chats and terminals
/// are made here, then opened.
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
    /// The host the home shows; nil for every host.
    var host: DeviceKey?
    /// What the home keeps of the sessions, the words searched for, and whether the search field
    /// is open.
    var shown = Directory.Shown.all
    var query = ""
    var searching = false
    /// The worktrees whose sessions are folded away in the list, by id.
    var folded: Set<String> = []
    /// The repositories whose worktrees are folded away in the list, by key.
    var foldedRepos: Set<Project.Key> = []
    /// The page of the list the person swiped to, a Mac's space; nil until they do, when the
    /// list shows the space the Mac shows.
    var space: Directory.Page.Key?
    /// Whether Settings shows, over everything, and the code of a host to add.
    var settings = false {
        didSet {
            if settings, !oldValue { dismissSearch() }
        }
    }
    var joining = false {
        didSet {
            if joining, !oldValue { dismissSearch() }
        }
    }
    /// New Worktree or Delete Worktree, over the home.
    var worktree: WorktreeSheet? {
        didSet {
            if worktree != nil, oldValue == nil { dismissSearch() }
        }
    }

    @ObservationIgnored private let phone: Phone
    /// The worktree this phone made in Cloud, by its id, whose container is still being made: a
    /// chat opens in it once it runs.
    @ObservationIgnored private var awaited: String?

    init(phone: Phone) {
        self.phone = phone
        panes = PaneKeeper(phone: phone)
    }

    /// The sessions the home lists: those it keeps, on the host shown, whose words hold the
    /// search's.
    var directory: Directory {
        Directory(phone, host: host, shown: shown, query: query)
    }

    /// Pushes `route`'s session onto the navigation stack at once, its tab made first so it
    /// catches up with its session before the push's transition starts.
    func open(_ route: Route) {
        dismissSearch()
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

    /// Pops `route` and anything pushed above it from the navigation stack.
    func pop(_ route: Route) {
        guard let index = stack.lastIndex(of: route) else { return }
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

    /// Puts the home's search away, clears its words and ends keyboard editing.
    func dismissSearch() {
        guard searching || !query.isEmpty else { return }
        if searching { searching = false }
        if !query.isEmpty { query = "" }
        Keyboard.dismiss()
    }

    /// Ends keyboard editing while searching, closing the search field too when it holds no words.
    func blurSearch() {
        guard searching else { return }
        Keyboard.dismiss()
        if query.isEmpty { searching = false }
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

    /// The pool's list as it is now: a chat opens in the worktree awaited once its container runs,
    /// and one whose making failed is awaited no more, its row saying why. The host and the failure
    /// of opening one, if one was opened.
    func listed(_ projects: [Project]) async -> (host: DeviceKey, failure: PhoneFailure?)? {
        guard let awaited,
            let made = projects.lazy.flatMap(\.worktrees).first(where: { $0.id == awaited })
        else { return nil }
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
