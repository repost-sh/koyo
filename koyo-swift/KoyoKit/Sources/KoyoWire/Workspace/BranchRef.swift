import Foundation

/// A branch of a project (`koyo_workspace_api::Ref`): one of its own, or a remote's as last
/// fetched.
package enum BranchRef: Codable, Hashable, Sendable {
    case local(String)
    case remote(remote: String, branch: String)

    private enum CodingKeys: String, CodingKey {
        case kind, remote, branch
    }

    package init(from decoder: any Decoder) throws {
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

    package func encode(to encoder: any Encoder) throws {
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
    package var shown: String {
        switch self {
        case .local(let branch): branch
        case .remote(let remote, let branch): "\(remote)/\(branch)"
        }
    }
}

/// What the person's new branches go under (`koyo_workspace_api::Prefix`): the GitHub username
/// the host knows, their own, or nothing.
package enum BranchPrefix: Codable, Hashable, Sendable {
    case githubUser
    case custom(String)
    case none

    private enum CodingKeys: String, CodingKey {
        case kind, prefix
    }

    /// As a Mac's settings say it (`Update.settings`).
    package init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        switch try container.decode(String.self, forKey: .kind) {
        case "githubUser": self = .githubUser
        case "custom": self = .custom(try container.decode(String.self, forKey: .prefix))
        case "none": self = .none
        case let other:
            throw DecodingError.dataCorruptedError(
                forKey: .kind,
                in: container,
                debugDescription: "no branch prefix is \(other)"
            )
        }
    }

    package func encode(to encoder: any Encoder) throws {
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
