import KoyoPhone
import KoyoWire
import Observation

/// Where the app is over the home: the session's screen it shows, or the overview, if any; the
/// session shown last, which the overview rings; the pane shown of each tab of the Macs' layouts
/// (`panes`); and whether Settings shows. A session opened from another's screen takes its place,
/// as choosing another tab does, so screens of sessions never stack. New chats and terminals are
/// made here, then opened.
@MainActor
@Observable
final class Navigator {
    /// The screens over the home: a session's or the overview, or none.
    var path: [Route] = []
    /// The session shown last.
    private(set) var current: SessionID?
    /// What the phone does to the Macs' layouts, and the pane it shows of each of their tabs.
    let panes: PaneKeeper
    /// Whether Settings shows, over everything.
    var settings = false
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

    /// Shows `route`'s session, or the overview, in place of what's showing.
    func open(_ route: Route) {
        path = [route]
    }

    /// Back to the home.
    func home() {
        path = []
    }

    /// `session`'s screen shows.
    func showing(_ session: SessionID) {
        current = session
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
