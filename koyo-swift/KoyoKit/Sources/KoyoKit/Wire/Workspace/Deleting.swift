import Foundation

/// What deleting a worktree loses (`koyo_workspace_api::Loss`), as its host said: handed back as
/// it is to delete it, which deletes no more than this.
public struct Loss: Codable, Hashable, Sendable {
    /// What the worktree has checked out.
    public let head: Head
    /// The commit checked out.
    public let tip: String
    /// Files with uncommitted changes.
    public let changes: [String]
    /// Ignored files and folders, which go with the worktree's folder.
    public let ignored: [String]
    /// Commits that nothing else holds once it's gone, its branch with it.
    public let unmerged: Int
    /// Whether its branch was made along with it.
    public let madeHere: Bool
}

/// What deleting a worktree would do, as its host said (`koyo_phone::deleting::Deleting`).
public struct Deleting: Decodable, Hashable, Sendable {
    /// What deleting it loses and does, in the Mac's words, in the order its Delete says them.
    public struct Said: Decodable, Hashable, Sendable {
        /// "Nothing uncommitted is lost.", or how many changes are.
        public let changes: String
        /// The changed files named under it, a few at most.
        public let files: [String]
        /// What sums up the changed files not named.
        public let more: String?
        /// The commits lost with a worktree on no branch.
        public let commits: String?
        public let ignored: String?
        /// The terminals that stop.
        public let terminals: String?
        /// The copies parked on the pool's other hosts that go too.
        public let copies: [String]
        /// What's shown with the toggle that takes its branch along; nil for a worktree with no
        /// branch checked out.
        public let branch: Branch?

        /// The branch Delete offers to take along: its name, the note under the toggle, and
        /// whether that note warns, as some of its commits would be lost.
        public struct Branch: Decodable, Hashable, Sendable {
            public let name: String
            public let note: String
            public let warns: Bool
        }

        /// Every line, in order: the changes, each file named, what sums up the rest, then the
        /// commits, the ignored files, the terminals and the copies.
        public var lines: [String] {
            [changes] + files + [more, commits, ignored, terminals].compactMap(\.self) + copies
        }
    }

    public let loss: Loss
    /// Whether its branch goes along unless the person says otherwise.
    public let deleteBranch: Bool
    public let said: Said

    private enum CodingKeys: String, CodingKey {
        case loss, said
        case deleteBranch = "delete_branch"
    }
}
