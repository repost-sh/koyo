import Foundation

/// A project of the pool, as the core lists every host's in one (`docs/hosts.md` 6.6): by its key,
/// its name, and its worktrees, each once, on the host it's current on.
package struct Project: Decodable, Hashable, Sendable, Identifiable {
    package let key: Key
    package let name: String
    package let worktrees: [Worktree]

    package var id: Key { key }

    package init(key: Key, name: String, worktrees: [Worktree]) {
        self.key = key
        self.name = name
        self.worktrees = worktrees
    }

    /// What a project is known by on every host that holds it: its repository's remote,
    /// normalised, or the key a host minted for it.
    package enum Key: Codable, Hashable, Sendable {
        case remote(String)
        case minted(String)

        private enum CodingKeys: String, CodingKey {
            case kind, remote, id
        }

        package init(from decoder: any Decoder) throws {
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

        package func encode(to encoder: any Encoder) throws {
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

extension Project {
    /// Its main checkout on `host`, which names the project there.
    package func checkout(on host: DeviceKey) -> Worktree? {
        worktrees.first { $0.main && $0.host == host }
    }

    /// The main checkout New Worktree reads the branches on: `host`'s, else the first host's
    /// that has one, as the Mac reads them on a host that holds the project.
    package func base(near host: DeviceKey) -> Worktree? {
        checkout(on: host) ?? worktrees.first(where: \.main)
    }
}
