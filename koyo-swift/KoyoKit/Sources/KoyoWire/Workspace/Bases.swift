import Foundation

/// What new worktrees of a project start from, and where its host makes them
/// (`koyo_phone::worktrees::Bases`).
package struct Bases: Decodable, Hashable, Sendable {
    /// A branch to start from, or to work on, and what Cloud says of it when it makes no
    /// worktree from it, its tip having no `.koyo/` environment.
    package struct Base: Decodable, Hashable, Sendable {
        package let branch: BranchRef
        package let noEnvironment: String?

        private enum CodingKeys: String, CodingKey {
            case branch
            case noEnvironment = "no_environment"
        }
    }

    /// The branch an environment was saved on, which Cloud offers to start from in place of a
    /// base with none, and what's said beside the offer.
    package struct Offered: Decodable, Hashable, Sendable {
        package let branch: BranchRef
        package let said: String
    }

    /// What a new branch goes under, if anything.
    package let prefix: String?
    /// Most recently committed to first.
    package let branches: [Base]
    /// The one picked at first.
    package let `default`: BranchRef?
    /// The folder the host makes the project's worktrees in.
    package let folder: String
    package let environment: Offered?
}

/// What a worktree is made as, said under its name as it's typed: the branch it checks out, which
/// may yet get a number if its name is taken, and its folder where the host's folder is known.
package struct WorktreePreview: Decodable, Hashable, Sendable {
    package let branch: String
    package let folder: String?
}
