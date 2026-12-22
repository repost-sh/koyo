import KoyoWire

/// The sessions a home lists, by their keys: each chat a tab shows and each terminal, as its host
/// lists it, in a worktree of the home or in none, which every screen reads a session's summary
/// from; the hosts the home knows; and those whose chats, and whose terminals, it heard, which
/// what's kept of a session it no longer lists is let go by, and by none else.
package struct HomeSessions: Equatable {
    private var listed: [SessionID: Session] = [:]
    private var hosts: Set<DeviceKey> = []
    private var chatsHeard: Set<DeviceKey> = []
    private var terminalsHeard: Set<DeviceKey> = []

    package init() {}

    /// The sessions `home` lists.
    package init(_ home: Home) {
        listed = Dictionary(home.sessions.map { ($0.id, $0) }) { _, last in last }
        hosts = Set(home.hosts.map(\.key))
        chatsHeard = Set(home.hosts.filter(\.chatsHeard).map(\.key))
        terminalsHeard = Set(home.hosts.filter(\.terminalsHeard).map(\.key))
    }

    /// The session `id` names; nil while the home lists none.
    package subscript(id: SessionID) -> Session? { listed[id] }

    /// Each host's chats a tab shows.
    package var openChats: [DeviceKey: [ThreadSummary]] {
        var chats: [DeviceKey: [ThreadSummary]] = [:]
        for case .chat(let host, let thread) in listed.values {
            chats[host, default: []].append(thread)
        }
        return chats
    }

    /// Whether the home heard the terminals of the host of `terminal` and doesn't list it: it was
    /// closed.
    func lacks(_ terminal: TerminalKey) -> Bool {
        terminalsHeard.contains(terminal.host) && listed[.terminal(terminal)] == nil
    }

    /// The chats a tab shows of each host what's kept of its chats is pruned to, these sessions
    /// following `before` (`kept`).
    func chatsKept(after before: HomeSessions) -> [DeviceKey: Set<ChatKey>] {
        kept(\.chatsHeard, after: before) { if case .chat(let key) = $0 { key } else { nil } }
    }

    /// The terminals of each host what's kept of its terminals is pruned to, these sessions
    /// following `before` (`kept`).
    func terminalsKept(after before: HomeSessions) -> [DeviceKey: Set<TerminalKey>] {
        kept(\.terminalsHeard, after: before) {
            if case .terminal(let key) = $0 { key } else { nil }
        }
    }

    /// What's kept of each host's sessions of a kind, those `kind` gives the key of, is pruned to,
    /// these sessions following `before`: of each host whose sessions of the kind were `heard`, and
    /// weren't before or were others, those; of each host `before` knew and these don't, which left
    /// the pool, none. A host whose sessions of the kind weren't heard, or are the same, isn't one.
    private func kept<Key: Hashable>(
        _ heard: KeyPath<HomeSessions, Set<DeviceKey>>,
        after before: HomeSessions,
        of kind: (SessionID) -> Key?
    ) -> [DeviceKey: Set<Key>] {
        let now = keys(of: kind)
        let then = before.keys(of: kind)
        var kept: [DeviceKey: Set<Key>] = [:]
        for host in self[keyPath: heard]
        where !before[keyPath: heard].contains(host) || now[host] != then[host] {
            kept[host] = now[host] ?? []
        }
        for host in before.hosts.subtracting(hosts) { kept[host] = [] }
        return kept
    }

    /// The keys of each host's sessions of a kind, those `kind` gives one of.
    private func keys<Key: Hashable>(of kind: (SessionID) -> Key?) -> [DeviceKey: Set<Key>] {
        var keys: [DeviceKey: Set<Key>] = [:]
        for id in listed.keys {
            if let key = kind(id) { keys[id.host, default: []].insert(key) }
        }
        return keys
    }
}
