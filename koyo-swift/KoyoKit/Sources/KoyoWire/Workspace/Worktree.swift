import Foundation

/// What a checkout has checked out: a branch by its short name, or a commit by its hash.
package enum Head: Codable, Hashable, Sendable {
    case branch(String)
    case detached(String)

    package func encode(to encoder: any Encoder) throws {
        switch self {
        case .branch(let name): try encoder.variant("branch", name)
        case .detached(let hash): try encoder.variant("detached", hash)
        }
    }

    package init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "branch": self = .branch(try tagged.value())
        case "detached": self = .detached(try tagged.value())
        default: throw tagged.unknown("head")
        }
    }

    /// What a person calls it: the branch, or the commit's first seven digits.
    package var shown: String {
        switch self {
        case .branch(let name): name
        case .detached(let hash): String(hash.prefix(7))
        }
    }
}

/// A checkout of a project, its main checkout or a linked worktree, on the host it's current on:
/// by its id, the same on every host.
package struct Worktree: Decodable, Hashable, Sendable, Identifiable {
    /// How a worktree's container in Cloud stands (`koyo_workspace_api::ContainerState`): being
    /// made, running, or failed at a step.
    package enum Container: Decodable, Hashable, Sendable {
        case working, running, failed

        private enum CodingKeys: String, CodingKey {
            case kind
        }

        package init(from decoder: any Decoder) throws {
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

    package let id: String
    package let host: DeviceKey
    package let path: String
    package let head: Head
    package let main: Bool
    /// Its container in Cloud, from the first step of its making on; nil for a folder.
    package let container: Container?
    /// What the Mac's row says of its container: the step of its making under way, or the one
    /// that failed; nil for a folder and once the container runs, when the worktree is ready.
    package let said: String?

    /// Whether a session can be opened in it: a folder, or a container that runs.
    package var ready: Bool {
        container == nil || container == .running
    }
}

extension Worktree {
    /// Whether `path` is its folder or in it.
    package func holds(_ path: String) -> Bool {
        path == self.path || path.hasPrefix(self.path + "/")
    }
}
