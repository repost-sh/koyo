import KoyoWire
import Observation

/// What the phone keeps of each terminal while the app runs: the last screen it showed on this
/// phone while attached, which its page draws first as it opens again, and the font size the person
/// pinched it to. Each terminal's is held apart (`KeptTerminal`), so a new screen or size of one
/// redraws what reads that one and nothing else: only the first thing kept of a terminal, or its
/// going, changes what reads them all. Kept as the terminal goes on, and forgotten as it closes or
/// leaves its host's list.
@MainActor
package struct Screens {
    private var held: [TerminalKey: KeptTerminal] = [:]

    /// The last screen `key` showed, nil before one did.
    package subscript(key: TerminalKey) -> TerminalFrame? { held[key]?.frame }

    /// Where what's kept of `key` is, once something is.
    func holder(of key: TerminalKey) -> KeptTerminal? { held[key] }

    /// Whether it holds anything of a terminal of `host`.
    func hasAny(on host: DeviceKey) -> Bool {
        held.keys.contains { $0.host == host }
    }

    /// The terminals of `host` it holds something of, other than `kept`.
    func held(on host: DeviceKey, besides kept: Set<TerminalKey>) -> [TerminalKey] {
        held.keys.filter { $0.host == host && !kept.contains($0) }
    }

    /// Makes a place for what's kept of `key`, the first time.
    mutating func hold(_ key: TerminalKey) -> KeptTerminal {
        let made = KeptTerminal()
        held[key] = made
        return made
    }

    mutating func forget(_ keys: [TerminalKey]) {
        for key in keys { held[key] = nil }
    }
}

/// What's kept of one terminal, observed alone.
@MainActor
@Observable
final class KeptTerminal {
    /// The last screen it showed, nil before one did.
    var frame: TerminalFrame?
    /// The font size the person pinched it to, in points before Dynamic Type scales it; nil while
    /// it's drawn in Settings' size.
    var fontSize: Double?
}
