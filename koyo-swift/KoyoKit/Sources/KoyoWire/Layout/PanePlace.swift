import Foundation

/// Where a pane of a Mac's layout is after a split, a reopen or a move: its id, its tab's place
/// and its worktree's checkout path.
package struct PanePlace: Decodable, Hashable, Sendable {
    package let pane: UInt64
    package let tab: Int
    package let worktree: String
}

/// What a close of a pane or a tab of a Mac's layout took: the number `PhoneRequest.reopen`
/// brings it back with, while the Mac keeps it.
package struct PaneClosed: Decodable, Hashable, Sendable {
    package let reopen: UInt64?
}
