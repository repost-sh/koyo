import KoyoWire

/// Which session: a chat or a terminal on its host.
package enum SessionID: Hashable, Sendable {
    case chat(ChatKey)
    case terminal(TerminalKey)

    /// The host it's open on.
    package var host: DeviceKey {
        switch self {
        case .chat(let key): key.host
        case .terminal(let key): key.host
        }
    }
}

extension Session: Identifiable {
    package var id: SessionID {
        switch self {
        case .chat(let host, let thread): .chat(ChatKey(host: host, thread: thread.id))
        case .terminal(let host, let terminal):
            .terminal(TerminalKey(host: host, terminal: terminal.record.handle))
        }
    }
}
