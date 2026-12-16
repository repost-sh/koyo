import KoyoPhone
import KoyoWire
import Observation

/// Where the app is: whether the zoom space shows a session up close, which the home's list gives
/// way to, and the session it's asked to open; the pane shown of each tab of the Macs' layouts
/// (`panes`); what the home and the overview keep, the host shown, one picked or every host, the
/// filter and the search, and the worktrees folded away; and whether Settings or a host's code
/// shows. A session opened takes the place of the one up close, as choosing another tab does. New
/// chats and terminals are made here, then opened.
@MainActor
@Observable
final class Navigator {
    /// Whether the space shows a session up close, or zooms toward one.
    var upClose = false
    /// The session the space is asked to open up close, until it has.
    var opening: Route?
    /// What the phone does to the Macs' layouts, and the pane it shows of each of their tabs.
    let panes: PaneKeeper
    /// The host the home and the overview show, picked in either; nil for every host.
    var host: DeviceKey?
    /// What the home and the overview keep of the sessions, the words searched for, and whether
    /// the search field is open.
    var shown = Directory.Shown.all
    var query = ""
    var searching = false
    /// The worktrees whose sessions are folded away, by id, in the list and the overview alike.
    var folded: Set<String> = []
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

    /// Has the space show `route`'s session up close, in place of what's showing.
    func open(_ route: Route) {
        opening = route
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
