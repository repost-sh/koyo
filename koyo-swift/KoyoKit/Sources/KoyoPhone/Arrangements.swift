import KoyoWire
import Observation

/// How each worktree's sessions are laid out, as the core last said it (`Update.layout`): as the
/// tabs of the Mac's app where its project lives lay them out; or alone, each on its own, nil,
/// where no Mac lays the worktree out or its Mac's app never answered, and before the core said it,
/// when a session's screen keeps the tab the phone keeps of it. Each is held apart
/// (`HeldLayout`), so a new layout of one worktree wakes what reads that one and nothing else: only
/// a worktree's first, or their going, changes what reads them all.
@MainActor
package struct Arrangements {
    private var held: [LayoutKey: HeldLayout] = [:]

    /// The Mac's layout of the worktree `key` names; nil while it stands alone.
    package subscript(key: LayoutKey) -> MacLayout? { held[key]?.layout }

    /// Where the layout of the worktree `key` names is held, once the core said it.
    func holder(of key: LayoutKey) -> HeldLayout? { held[key] }

    /// Holds `layout`, the first of the worktree `key` names.
    mutating func hold(_ layout: MacLayout?, for key: LayoutKey) {
        held[key] = HeldLayout(layout)
    }
}

/// One worktree's layout, observed alone.
@MainActor
@Observable
final class HeldLayout {
    var layout: MacLayout?

    init(_ layout: MacLayout?) {
        self.layout = layout
    }
}
