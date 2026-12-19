import KoyoPhone
import KoyoWire
import Observation

/// Manages sibling `TerminalSession`s and shared `TerminalInput` for any split tab (whether
/// opened from a terminal or from a chat) so terminal panes stay warm and live while swiping.
@MainActor
@Observable
final class PaneTerminals {
    let input = TerminalInput()
    /// The terminal as it stands now, while the Mac's question before closing it is asked.
    var busy: TerminalRecord?
    var composing = false
    /// Which terminal pane of the split tab is currently active, if any.
    var activeKey: TerminalKey?

    @ObservationIgnored private let phone: Phone
    @ObservationIgnored private var primaryKey: TerminalKey?
    @ObservationIgnored private var retainedPrimary: TerminalKey?
    @ObservationIgnored private var sessions: [TerminalKey: TerminalSession] = [:]
    @ObservationIgnored private var watched: Set<TerminalKey> = []

    init(phone: Phone, primary: TerminalKey? = nil) {
        self.phone = phone
        if let primary {
            primaryKey = primary
            activeKey = primary
            if phone.retainWatch(ifWatching: primary) {
                retainedPrimary = primary
            }
            _ = session(for: primary)
        }
    }

    /// The session for the currently active terminal pane, if any.
    var activeSession: TerminalSession? {
        if let activeKey, let found = sessions[activeKey] { return found }
        if let primaryKey, let found = sessions[primaryKey] { return found }
        return sessions.values.first
    }

    /// Returns a warm `TerminalSession` for `key`, creating and registering it on first access.
    func session(for key: TerminalKey) -> TerminalSession {
        if let existing = sessions[key] { return existing }
        let made = TerminalSession(
            phone: phone,
            host: key.host,
            terminal: key.terminal,
            showing: phone.screens[key]
        )
        made.registerForFrames()
        sessions[key] = made
        return made
    }

    /// The ground of the terminal `session` names, as its screen has it; nil for any other session.
    func ground(of session: SessionID?) -> RGB? {
        guard case .terminal(let key) = session else { return nil }
        return self.session(for: key).background ?? phone.terminalColors(of: key.host)?.background
    }

    /// Keeps every terminal pane in `tab` watched as an observer while the split tab is open.
    func syncWatchers(for tab: SessionTab) {
        let wanted = Set(
            tab.panes.compactMap(\.terminal).map { TerminalKey(host: tab.host, terminal: $0) }
        )
        for added in wanted.subtracting(watched) {
            _ = session(for: added)
            phone.watch(added)
        }
        for removed in watched.subtracting(wanted) {
            phone.unwatch(removed)
            if removed != primaryKey {
                sessions.removeValue(forKey: removed)?.detach()
            }
        }
        watched = wanted
    }

    /// Moves active terminal focus to `key` inside this split tab, keeping the keyboard up when
    /// handing off from an open terminal or chat keyboard.
    func activate(_ key: TerminalKey, keepKeyboard: Bool = false) {
        if activeKey != key { activeKey = key }
        input.activate(key, keepKeyboard: keepKeyboard)
    }

    /// Detaches all live and watched sessions held for this split tab.
    func letGo() {
        for key in watched { phone.unwatch(key) }
        watched.removeAll()
        for held in sessions.values { held.detach() }
        if let retained = retainedPrimary {
            retainedPrimary = nil
            phone.unwatch(retained)
        }
    }

    /// Asks first when the active terminal's program is busy; else closes it on every device.
    func askToClose() async {
        guard let target = activeSession else { return }
        let failed = await phone.perform(.terminals(host: target.key.host)) { answer in
            guard case .terminals(let listed) = answer else { return }
            let now = listed.map(\.record).first { $0.handle == target.key.terminal }
            if let now, now.busy {
                busy = now
            } else {
                await target.close()
            }
        }
        if let failed { target.failure = failed }
    }
}
