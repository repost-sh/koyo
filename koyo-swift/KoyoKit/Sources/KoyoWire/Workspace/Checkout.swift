import Foundation

/// What a worktree's checkout has changed since its last commit, how its branch stands against
/// where it's published, and its pull request, as its host last said (`koyo_phone::Checkout`).
package struct Checkout: Decodable, Hashable, Sendable {
    /// The lines added and removed across the files changed.
    package let added: Int
    package let removed: Int
    /// "3 files", "No changes".
    package let changes: String
    /// What there is to do next with what's committed; nil for nothing.
    package let next: Next?
    /// Its branch's pull request; nil while it has none.
    package let pullRequest: PullRequest?

    private enum CodingKeys: String, CodingKey {
        case added, removed, changes, next
        case pullRequest = "pull_request"
    }

    /// How a branch stands against where it's published, and the words for it: "2 commits to push".
    package struct Next: Decodable, Hashable, Sendable {
        package enum Kind: String, Decodable, Hashable, Sendable {
            case publish, push, pull, diverged
            case createPullRequest = "create_pull_request"
        }

        package let kind: Kind
        package let says: String
    }

    /// A pull request, and its page.
    package struct PullRequest: Decodable, Hashable, Sendable {
        package enum State: String, Decodable, Hashable, Sendable {
            case draft, open, merged, closed
        }

        /// "#12 Title".
        package let says: String
        /// How it stands: "Open".
        package let stands: String
        package let state: State
        package let url: URL
    }
}
