import Foundation
import KoyoWire

/// The pool as the screens read it: its hosts and devices, and its projects, followed host by
/// host.
extension Phone {
    /// The pool's hosts, by name: every member that listens somewhere.
    package var hosts: [Device] {
        devices.filter { $0.address != nil && $0.state != .thisDevice }
    }

    /// The pool's devices, this phone first, then by name.
    package var devices: [Device] {
        guard case .member(let devices, _) = state else { return [] }
        return devices.sorted { first, second in
            if (first.state == .thisDevice) != (second.state == .thisDevice) {
                return first.state == .thisDevice
            }
            return first.name.localizedStandardCompare(second.name) == .orderedAscending
        }
    }

    /// The device `key` names, as the core last said.
    package func device(_ key: DeviceKey) -> Device? {
        devices.first { $0.key == key }
    }

    /// The project known by `key`, as the core last listed it.
    package func project(_ key: Project.Key) -> Project? {
        projects.first { $0.key == key }
    }

    /// Follows `host`'s projects and the worktrees of each, which the core lists with every other
    /// host's as one, then as they change there (`take`). Its failure, if it failed.
    package func followProjects(on host: DeviceKey) async -> PhoneFailure? {
        await perform(.projects(host: host))
    }
}
