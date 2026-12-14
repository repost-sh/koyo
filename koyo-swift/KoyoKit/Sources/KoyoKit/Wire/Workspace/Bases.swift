import Foundation

/// What new worktrees of a project start from, and where its host makes them
/// (`koyo_phone::worktrees::Bases`).
public struct Bases: Decodable, Hashable, Sendable {
    /// A branch to start from, or to work on, and what Cloud says of it when it makes no
    /// worktree from it, its tip having no `.koyo/` environment.
    public struct Base: Decodable, Hashable, Sendable {
        public let branch: BranchRef
        public let noEnvironment: String?

        private enum CodingKeys: String, CodingKey {
            case branch
            case noEnvironment = "no_environment"
        }
    }

    /// The branch an environment was saved on, which Cloud offers to start from in place of a
    /// base with none, and what's said beside the offer.
    public struct Offered: Decodable, Hashable, Sendable {
        public let branch: BranchRef
        public let said: String
    }

    /// What a new branch goes under, if anything.
    public let prefix: String?
    /// Most recently committed to first.
    public let branches: [Base]
    /// The one picked at first.
    public let `default`: BranchRef?
    /// The folder the host makes the project's worktrees in.
    public let folder: String
    public let environment: Offered?
}

/// What a worktree is made as, said under its name as it's typed: the branch it checks out, which
/// may yet get a number if its name is taken, and its folder where the host's folder is known.
public struct WorktreePreview: Decodable, Hashable, Sendable {
    public let branch: String
    public let folder: String?
}
