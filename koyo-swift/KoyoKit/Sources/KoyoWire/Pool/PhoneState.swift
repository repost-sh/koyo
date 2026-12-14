import Foundation

/// What the phone says of itself: in no pool, a member with the pool's devices, or removed.
package enum PhoneState: Decodable, Hashable, Sendable {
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

    package init(from decoder: any Decoder) throws {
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
