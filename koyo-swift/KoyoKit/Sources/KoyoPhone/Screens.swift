import KoyoWire
import Observation

/// The last screen each terminal showed on this phone while attached, which its page draws first
/// as it opens again, each held apart (`LastScreen`), so a new screen of one terminal redraws what
/// reads that one and nothing else: only a terminal's first screen, or its going, changes what
/// reads them all. Kept as the terminal goes on, and forgotten as it closes or leaves its host's
/// list.
@MainActor
package struct Screens {
    private var held: [TerminalKey: LastScreen] = [:]

    /// The last screen `key` showed, nil before one did.
    package subscript(key: TerminalKey) -> TerminalFrame? { held[key]?.frame }

    /// Where `key`'s last screen is held, once it showed one.
    func holder(of key: TerminalKey) -> LastScreen? { held[key] }

    /// Whether it holds any screen of `host`.
    func hasAny(on host: DeviceKey) -> Bool {
        held.keys.contains { $0.host == host }
    }

    /// The terminals of `host` it holds a screen of, other than `kept`.
    func held(on host: DeviceKey, besides kept: Set<TerminalKey>) -> [TerminalKey] {
        held.keys.filter { $0.host == host && !kept.contains($0) }
    }

    /// Holds `frame`, its terminal's first screen.
    mutating func hold(_ frame: TerminalFrame) {
        held[frame.key] = LastScreen(frame)
    }

    mutating func forget(_ keys: [TerminalKey]) {
        for key in keys { held[key] = nil }
    }
}

/// One terminal's last screen, observed alone.
@MainActor
@Observable
final class LastScreen {
    var frame: TerminalFrame

    init(_ frame: TerminalFrame) {
        self.frame = frame
    }
}
