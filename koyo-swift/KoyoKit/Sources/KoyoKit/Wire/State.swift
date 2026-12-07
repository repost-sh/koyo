import Foundation

/// A host's service, as the gateway names it.
public enum Service: String, Codable, CodingKeyRepresentable, Hashable, Sendable, CaseIterable {
    case terminals, chats, workspace
}

/// Which side of a call speaks the older wire, and the release the side behind needs.
public enum Behind: Decodable, Hashable, Sendable {
    case thisDevice(needs: String)
    case thatDevice(needs: String)

    enum CodingKeys: String, CodingKey {
        case thisDevice = "this_device"
        case thatDevice = "that_device"
    }
}

/// How a host's service stands from this phone, once something was asked of it.
public enum ServiceState: Decodable, Hashable, Sendable {
    case online
    case offline
    case behind(needs: String)

    private struct Needs: Decodable { let needs: String }

    public init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "online": self = .online
        case "offline": self = .offline
        case "behind": self = .behind(needs: try tagged.value(Needs.self).needs)
        default: throw tagged.unknown("service state")
        }
    }
}

/// How a device stands from this phone.
public enum DeviceState: Decodable, Hashable, Sendable {
    case thisDevice
    case connected
    /// A host whose connection ended, which this phone is calling again and hasn't yet failed
    /// to reach.
    case reconnecting
    /// A host this phone couldn't reach the last time it called, and is calling again.
    case offline
    case behind(Behind)
    /// A host whose address another key answers at: it was set up again, and this phone joins it
    /// with its new code. The network is fine.
    case setUpAgain
    /// Another phone, which listens nowhere, and which this one never calls.
    case notAHost

    public init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "this_device": self = .thisDevice
        case "connected": self = .connected
        case "reconnecting": self = .reconnecting
        case "offline": self = .offline
        case "behind": self = .behind(try tagged.value())
        case "set_up_again": self = .setUpAgain
        case "not_a_host": self = .notAHost
        default: throw tagged.unknown("device state")
        }
    }
}

/// A device of the pool.
public struct Device: Decodable, Hashable, Sendable, Identifiable {
    public let key: DeviceKey
    /// The name it gives itself: shown, never trusted.
    public let name: String
    /// Where its gateway listens; nil for a phone.
    public let address: String?
    public let state: DeviceState
    /// How a host's services stand, those the phone asked something of.
    public let services: [Service: ServiceState]

    public var id: DeviceKey { key }
}

/// What the phone says of itself: in no pool, a member with the pool's devices, or removed.
public enum PhoneState: Decodable, Hashable, Sendable {
    case alone
    /// A member: the pool's devices, and how many times this phone joined a pool with a code
    /// since its core started. A list under another count than the one before is the pool this
    /// phone's own join brought; equal or not is all the count says.
    case member(devices: [Device], joins: UInt64)
    /// Out of the pool for good, removed by a member or having left: the app forgets its key
    /// and joins anew under a new one.
    case removed

    private struct Member: Decodable {
        let devices: [Device]
        let joins: UInt64
    }

    public init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "alone": self = .alone
        case "removed": self = .removed
        case "member":
            let member = try tagged.value(Member.self)
            self = .member(devices: member.devices, joins: member.joins)
        default: throw tagged.unknown("phone state")
        }
    }
}
