import Foundation

/// What deleting a worktree loses (`koyo_workspace_api::Loss`), as its host said: handed back as
/// it is to delete it, which deletes no more than this.
package struct Loss: Codable, Hashable, Sendable {
    /// What the worktree has checked out.
    package let head: Head
    /// The commit checked out.
    package let tip: String
    /// Files with uncommitted changes.
    package let changes: [String]
    /// Ignored files and folders, which go with the worktree's folder.
    package let ignored: [String]
    /// Commits that nothing else holds once it's gone, its branch with it.
    package let unmerged: Int
    /// Whether its branch was made along with it.
    package let madeHere: Bool
}

/// What deleting a worktree would do, as its host said (`koyo_phone::deleting::Deleting`).
package struct Deleting: Decodable, Hashable, Sendable {
    /// What deleting it loses and does, in the Mac's words, in the order its Delete says them.
    package struct Said: Decodable, Hashable, Sendable {
        /// "Nothing uncommitted is lost.", or how many changes are.
        package let changes: String
        /// The changed files named under it, a few at most.
        package let files: [String]
        /// What sums up the changed files not named.
        package let more: String?
        /// The commits lost with a worktree on no branch.
        package let commits: String?
        package let ignored: String?
        /// The terminals that stop.
        package let terminals: String?
        /// The copies parked on the pool's other hosts that go too.
        package let copies: [String]
        /// What's shown with the toggle that takes its branch along; nil for a worktree with no
        /// branch checked out.
        package let branch: Branch?

        /// The branch Delete offers to take along: its name, the note under the toggle, and
        /// whether that note warns, as some of its commits would be lost.
        package struct Branch: Decodable, Hashable, Sendable {
            package let name: String
            package let note: String
            package let warns: Bool
        }

        /// Every line, in order: the changes, each file named, what sums up the rest, then the
        /// commits, the ignored files, the terminals and the copies.
        package var lines: [String] {
            [changes] + files + [more, commits, ignored, terminals].compactMap(\.self) + copies
        }
    }

    package let loss: Loss
    /// Whether its branch goes along unless the person says otherwise.
    package let deleteBranch: Bool
    package let said: Said

    private enum CodingKeys: String, CodingKey {
        case loss, said
        case deleteBranch = "delete_branch"
    }
}
