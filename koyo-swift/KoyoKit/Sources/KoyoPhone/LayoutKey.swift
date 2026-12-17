import KoyoWire

/// A worktree whose layout or checkout is followed: its host, as the projects list has it, and its
/// id.
package struct LayoutKey: Hashable, Sendable {
    package let host: DeviceKey
    package let worktree: String

    package init(host: DeviceKey, worktree: String) {
        self.host = host
        self.worktree = worktree
    }
}
