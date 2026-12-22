import KoyoWire

/// Each worktree's layout as the core says it, held apart for what reads one worktree's, a
/// session's screen (`arrangements`).
extension Phone {
    /// Takes in `layout` as the worktree `key`'s: what reads that worktree's wakes as it changes;
    /// what reads them all, as it's the worktree's first.
    func take(_ layout: MacLayout?, for key: LayoutKey) {
        if let held = arrangements.holder(of: key) {
            if held.layout != layout { held.layout = layout }
        } else {
            arrangements.hold(layout, for: key)
        }
    }
}
