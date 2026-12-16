import Foundation

/// A host's service, as the gateway names it.
package enum Service: String, Codable, CodingKeyRepresentable, Hashable, Sendable, CaseIterable {
    case terminals, chats, workspace
    /// A Mac's app, whose layouts, settings and look the phone follows: offline on a server, and
    /// on a Mac whose app doesn't run.
    case app
}

/// A Koyo build: the release it is of, and the commit it was built from.
package struct Build: Decodable, Hashable, Sendable {
    package let release: String
    package let commit: String

    package init(release: String, commit: String) {
        self.release = release
        self.commit = commit
    }
}

/// How a host's service stands from this phone, once something was asked of it.
package enum ServiceState: Decodable, Hashable, Sendable {
    case online
    case offline
    /// Its host answered, and the service isn't running there.
    case down
    /// It lacks a call the phone makes: its host runs `build`, behind this phone's.
    case behind(build: Build)

    private struct Built: Decodable { let build: Build }

    package init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "online": self = .online
        case "offline": self = .offline
        case "down": self = .down
        case "behind": self = .behind(build: try tagged.value(Built.self).build)
        default: throw tagged.unknown("service state")
        }
    }
}

/// How a device stands from this phone.
package enum DeviceState: Decodable, Hashable, Sendable {
    case thisDevice
    case connected
    /// A host whose connection ended, which this phone is calling again and hasn't yet failed
    /// to reach.
    case reconnecting
    /// A host this phone couldn't reach the last time it called, and is calling again.
    case offline
    /// A host whose address another key answers at: it was set up again, and this phone joins it
    /// with its new code. The network is fine.
    case setUpAgain
    /// Another phone, which listens nowhere, and which this one never calls.
    case notAHost

    package init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "this_device": self = .thisDevice
        case "connected": self = .connected
        case "reconnecting": self = .reconnecting
        case "offline": self = .offline
        case "set_up_again": self = .setUpAgain
        case "not_a_host": self = .notAHost
        default: throw tagged.unknown("device state")
        }
    }
}

/// The system a device of the pool runs, as it says in its entry: a computer's, macOS or Linux,
/// or a phone's.
package enum System: String, Decodable, Hashable, Sendable {
    case macOS
    case linux = "Linux"
    case iOS
}

/// A device of the pool.
package struct Device: Decodable, Hashable, Sendable, Identifiable {
    package let key: DeviceKey
    /// The name it gives itself: shown, never trusted.
    package let name: String
    /// Where its gateway listens; nil for a phone.
    package let address: String?
    /// The build it runs, as it last said.
    package let build: Build
    /// The system it runs, a Mac's, a Linux server's or a phone's, as its entry says.
    package let system: System
    package let state: DeviceState
    /// How a host's services stand, those the phone asked something of.
    package let services: [Service: ServiceState]

    package var id: DeviceKey { key }
}
