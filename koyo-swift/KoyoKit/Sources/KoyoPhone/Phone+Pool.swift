import Foundation
import KoyoWire

/// The pool as the screens read it: its hosts and devices.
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
            return Device.byName(first, second)
        }
    }

    /// The device `key` names, as the core last said.
    package func device(_ key: DeviceKey) -> Device? {
        guard case .member(let devices, _) = state else { return nil }
        return devices.first { $0.key == key }
    }
}

extension Device {
    /// Whether `first` comes before `second` by name, as a person sorts names.
    package static func byName(_ first: Device, _ second: Device) -> Bool {
        first.name.localizedStandardCompare(second.name) == .orderedAscending
    }
}
