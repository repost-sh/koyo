import KoyoWire
import os

/// The home as the core makes it (`Update.home`), and the sessions it lists, which every screen
/// reads a session's summary from.
extension Phone {
    private static let homeLog = Diagnostics.logger("home")

    /// Follows what the home is made of on `host`, each part asked for again now: its projects and
    /// their worktrees, its chats, its terminals, and of a Mac its spaces; the home comes once it's
    /// settled (`take`). Its failure, if it failed.
    package func followHome(on host: DeviceKey) async -> PhoneFailure? {
        await perform(.home(host: host))
    }

    /// Tells the core the host the person picked on the home, or every host: the home comes
    /// listed in its spaces, while it's a Mac whose spaces are followed.
    package func pickHost(_ host: DeviceKey?) {
        Task {
            if case .failure(let failed)? = await ask(.homeHost(host: host)) {
                Self.homeLog.warning("the host picked: \(failed.says, privacy: .public)")
            }
        }
    }

    /// The terminal `key` names, as the home lists it.
    package func listedTerminal(_ key: TerminalKey) -> TerminalSummary? {
        guard case .terminal(_, let terminal)? = sessions[.terminal(key)] else { return nil }
        return terminal
    }

    /// The chat `key` names, as the home lists it while a tab shows it.
    package func listedThread(_ key: ChatKey) -> ThreadSummary? {
        guard case .chat(_, let thread)? = sessions[.chat(key)] else { return nil }
        return thread
    }

    /// Takes in `home`, the core's, which is never the one before: the sessions it lists, its
    /// worktrees, and what's kept of a session it no longer lists let go, its last screen, its
    /// font size and its chat's caches, of each host whose sessions are others than before, as what
    /// it heard says (`HomeSessions.chatsKept`): of a host whose sessions it never heard, nothing
    /// is let go.
    func take(_ home: Home) {
        self.home = home
        let before = sessions
        let listed = HomeSessions(home)
        if sessions != listed { sessions = listed }
        let placed = HomeWorktrees(home)
        if worktrees != placed { worktrees = placed }
        for (host, kept) in listed.terminalsKept(after: before) {
            forgetScreens(on: host, besides: kept)
        }
        for (host, open) in listed.chatsKept(after: before) {
            applyChats(open, on: host)
        }
    }
}
