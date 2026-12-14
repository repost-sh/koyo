import Foundation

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
