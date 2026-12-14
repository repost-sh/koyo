import Foundation

/// A branch of a project (`koyo_workspace_api::Ref`): one of its own, or a remote's as last
/// fetched.
public enum BranchRef: Codable, Hashable, Sendable {
    case local(String)
    case remote(remote: String, branch: String)

    private enum CodingKeys: String, CodingKey {
        case kind, remote, branch
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let kind = try container.decode(String.self, forKey: .kind)
        let branch = try container.decode(String.self, forKey: .branch)
        switch kind {
        case "local": self = .local(branch)
        case "remote":
            self = .remote(
                remote: try container.decode(String.self, forKey: .remote),
                branch: branch
            )
        default:
            throw DecodingError.dataCorruptedError(
                forKey: .kind,
                in: container,
                debugDescription: "no branch is called \(kind)"
            )
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .local(let branch):
            try container.encode("local", forKey: .kind)
            try container.encode(branch, forKey: .branch)
        case .remote(let remote, let branch):
            try container.encode("remote", forKey: .kind)
            try container.encode(remote, forKey: .remote)
            try container.encode(branch, forKey: .branch)
        }
    }

    /// As the Mac names it: `main`, or `origin/main`.
    public var shown: String {
        switch self {
        case .local(let branch): branch
        case .remote(let remote, let branch): "\(remote)/\(branch)"
        }
    }
}

/// What the person's new branches go under (`koyo_workspace_api::Prefix`): the GitHub username
/// the host knows, their own, or nothing.
public enum BranchPrefix: Encodable, Hashable, Sendable {
    case githubUser
    case custom(String)
    case none

    private enum CodingKeys: String, CodingKey {
        case kind, prefix
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .githubUser: try container.encode("githubUser", forKey: .kind)
        case .custom(let prefix):
            try container.encode("custom", forKey: .kind)
            try container.encode(prefix, forKey: .prefix)
        case .none: try container.encode("none", forKey: .kind)
        }
    }
}

/// What a new worktree checks out (`koyo_workspace_api::Start`): a new branch from `base` under
/// `prefix`, what `branches` said new branches go under, or a branch itself.
public enum WorktreeStart: Encodable, Hashable, Sendable {
    case newBranch(base: BranchRef, prefix: String?)
    case existing(BranchRef)

    private enum CodingKeys: String, CodingKey {
        case kind, base, prefix, branch
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .newBranch(let base, let prefix):
            try container.encode("newBranch", forKey: .kind)
            try container.encode(base, forKey: .base)
            try container.encode(prefix, forKey: .prefix)
        case .existing(let branch):
            try container.encode("existing", forKey: .kind)
            try container.encode(branch, forKey: .branch)
        }
    }
}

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

/// One of the pool's Linux servers, which Cloud makes a worktree on, and why it can't take one
/// now, in the Mac's words, if it can't (`koyo_phone::worktrees::Server`).
public struct CloudServer: Decodable, Hashable, Sendable, Identifiable {
    public let key: DeviceKey
    public let name: String
    public let why: String?

    public var id: DeviceKey { key }
}

/// A file git ignores in a project's main checkout, which a worktree made in Cloud takes along
/// when it's ticked (`koyo_phone::worktrees::OfferedFile`).
public struct OfferedFile: Decodable, Hashable, Sendable, Identifiable {
    public let path: String
    public let size: UInt64
    /// Ticked at first.
    public let ticked: Bool

    public var id: String { path }
}

/// Where a new worktree is made (`koyo_phone::worktrees::On`): on the project's host, or in
/// Cloud on `server`, in a container of its own, taking the ticked offered files along.
public enum WorktreeOn: Encodable, Hashable, Sendable {
    case host
    case cloud(server: DeviceKey, files: [String])

    private struct Cloud: Encodable {
        let server: DeviceKey
        let files: [String]
    }

    public func encode(to encoder: any Encoder) throws {
        switch self {
        case .host: try encoder.variant("host")
        case .cloud(let server, let files):
            try encoder.variant("cloud", Cloud(server: server, files: files))
        }
    }
}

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
