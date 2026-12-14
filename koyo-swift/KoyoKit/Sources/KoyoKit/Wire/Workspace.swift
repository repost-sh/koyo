import Foundation

/// A project of the pool, as the core lists every host's in one (`docs/hosts.md` 6.6): by its key,
/// its name, and its worktrees, each once, on the host it's current on.
public struct Project: Decodable, Hashable, Sendable, Identifiable {
    public let key: Key
    public let name: String
    public let worktrees: [Worktree]

    public var id: Key { key }

    /// What a project is known by on every host that holds it: its repository's remote,
    /// normalised, or the key a host minted for it.
    public enum Key: Codable, Hashable, Sendable {
        case remote(String)
        case minted(String)

        private enum CodingKeys: String, CodingKey {
            case kind, remote, id
        }

        public init(from decoder: any Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            let kind = try container.decode(String.self, forKey: .kind)
            switch kind {
            case "remote": self = .remote(try container.decode(String.self, forKey: .remote))
            case "minted": self = .minted(try container.decode(String.self, forKey: .id))
            default:
                throw DecodingError.dataCorruptedError(
                    forKey: .kind,
                    in: container,
                    debugDescription: "no project key is called \(kind)"
                )
            }
        }

        public func encode(to encoder: any Encoder) throws {
            var container = encoder.container(keyedBy: CodingKeys.self)
            switch self {
            case .remote(let remote):
                try container.encode("remote", forKey: .kind)
                try container.encode(remote, forKey: .remote)
            case .minted(let id):
                try container.encode("minted", forKey: .kind)
                try container.encode(id, forKey: .id)
            }
        }
    }
}

/// What a checkout has checked out: a branch by its short name, or a commit by its hash.
public enum Head: Codable, Hashable, Sendable {
    case branch(String)
    case detached(String)

    public func encode(to encoder: any Encoder) throws {
        switch self {
        case .branch(let name): try encoder.variant("branch", name)
        case .detached(let hash): try encoder.variant("detached", hash)
        }
    }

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

/// A checkout of a project, its main checkout or a linked worktree, on the host it's current on:
/// by its id, the same on every host.
public struct Worktree: Decodable, Hashable, Sendable, Identifiable {
    /// How a worktree's container in Cloud stands (`koyo_workspace_api::ContainerState`): being
    /// made, running, or failed at a step.
    public enum Container: Decodable, Hashable, Sendable {
        case working, running, failed

        private enum CodingKeys: String, CodingKey {
            case kind
        }

        public init(from decoder: any Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            let kind = try container.decode(String.self, forKey: .kind)
            switch kind {
            case "working": self = .working
            case "running": self = .running
            case "failed": self = .failed
            default:
                throw DecodingError.dataCorruptedError(
                    forKey: .kind,
                    in: container,
                    debugDescription: "no container stands as \(kind)"
                )
            }
        }
    }

    public let id: String
    public let host: DeviceKey
    public let path: String
    public let head: Head
    public let main: Bool
    /// Its container in Cloud, from the first step of its making on; nil for a folder.
    public let container: Container?
    /// What the Mac's row says of its container: the step of its making under way, or the one
    /// that failed; nil for a folder and once the container runs, when the worktree is ready.
    public let said: String?

    /// Whether a session can be opened in it: a folder, or a container that runs.
    public var ready: Bool {
        container == nil || container == .running
    }
}

/// A terminal on a host, as its daemon lists it.
public struct TerminalRecord: Decodable, Hashable, Sendable, Identifiable {
    public struct Place: Decodable, Hashable, Sendable {
        public let path: String
    }

    /// How its program stands, as the daemon says.
    public let status: TerminalStatus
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

/// How a terminal's program stands, as its daemon says (`Status`).
public enum TerminalStatus: Hashable, Sendable, Decodable {
    case running
    case idle
    case needsInput
    case exited
    case unknown
    /// A word this build doesn't know, which a newer daemon may say.
    case other(String)

    public init(from decoder: any Decoder) throws {
        let word = try decoder.singleValueContainer().decode(String.self)
        self =
            switch word {
            case "running": .running
            case "idle": .idle
            case "needs_input": .needsInput
            case "exited": .exited
            case "unknown": .unknown
            default: .other(word)
            }
    }
}

/// A terminal in a list: its record, and the last of its screen.
public struct TerminalSummary: Decodable, Hashable, Sendable {
    public let record: TerminalRecord
    public let preview: String
}
