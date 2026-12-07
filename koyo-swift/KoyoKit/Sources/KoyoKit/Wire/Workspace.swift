import Foundation

/// A project the host's workspace service knows: a repository's folder, and its name.
public struct Project: Decodable, Hashable, Sendable, Identifiable {
    public let path: String
    public let name: String

    public var id: String { path }
}

/// What a checkout has checked out: a branch by its short name, or a commit by its hash.
public enum Head: Decodable, Hashable, Sendable {
    case branch(String)
    case detached(String)

    public init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "branch": self = .branch(try tagged.value())
        case "detached": self = .detached(try tagged.value())
        default: throw tagged.unknown("head")
        }
    }

    /// What a person calls it: the branch, or the commit's first seven digits.
    public var shown: String {
        switch self {
        case .branch(let name): name
        case .detached(let hash): String(hash.prefix(7))
        }
    }
}

/// A checkout of a project: its main checkout or a linked worktree.
public struct Worktree: Decodable, Hashable, Sendable, Identifiable {
    public let path: String
    public let head: Head
    public let main: Bool

    public var id: String { path }
}

/// A project's worktrees, as `follow` answers them, the main checkout first.
public struct Listing: Decodable, Hashable, Sendable {
    public let worktrees: [Worktree]
}

/// A followed project's worktrees, as they are now.
public struct Followed: Decodable, Hashable, Sendable {
    public let project: String
    public let worktrees: [Worktree]
}

/// A terminal on a host, as its daemon lists it.
public struct TerminalRecord: Decodable, Hashable, Sendable, Identifiable {
    public struct Place: Decodable, Hashable, Sendable {
        public let path: String
    }

    /// How its program stands, as the daemon says: `running`, `idle`, `needs_input`, `exited`
    /// or `unknown`.
    public let status: String
    /// Why it stands so: `prompt` when the shell waits at its prompt.
    public let statusReason: String
    public let handle: String
    public let worktree: Place?
    public let name: String
    public let title: String?
    public let cwd: String

    public var id: String { handle }

    private enum CodingKeys: String, CodingKey {
        case status, handle, worktree, name, title, cwd
        case statusReason = "status_reason"
    }

    /// What it shows as: what its program titled it, else its name.
    public var shown: String {
        if let title, !title.isEmpty { return title }
        return name
    }
}

/// A terminal in a list: its record, and the last of its screen.
public struct TerminalSummary: Decodable, Hashable, Sendable {
    public let record: TerminalRecord
    public let preview: String
}
