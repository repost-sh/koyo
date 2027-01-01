import Foundation

/// A change to what a chat is set to (`UpdateParams`), as its composer's chips make one: a
/// setting left nil stays as it is, and one set to nil goes back to what the agent's settings
/// choose.
package struct ThreadChange: Encodable, Hashable, Sendable {
    package let threadId: String
    package var model: String??
    package var effort: Effort??
    package var fast: Bool?
    package var permission: PermissionMode??
    package var contextWindow: Int??

    /// What asks nothing of the chat `thread`, for what's to change to go over.
    package init(thread: String) {
        threadId = thread
    }
}
