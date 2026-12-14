import Foundation

/// Why a host refused this phone (`Refusal`).
package enum Refusal: Decodable, Hashable, Sendable {
    case notInPool, removed, codeRefused, badProof, badEntry
    case unchanged(String)
    case notOffered(Service)
    case serviceDown(Service, String)

    package init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "not_in_pool": self = .notInPool
        case "removed": self = .removed
        case "code_refused": self = .codeRefused
        case "bad_proof": self = .badProof
        case "bad_entry": self = .badEntry
        case "unchanged": self = .unchanged(try tagged.value())
        case "not_offered": self = .notOffered(try tagged.value())
        case "service_down":
            var fields = try tagged.fields()
            self = .serviceDown(try fields.decode(Service.self), try fields.decode(String.self))
        default: throw tagged.unknown("refusal")
        }
    }
}

/// Why a host refused what it was asked to change in the pool (`AskRefused`).
package enum AskRefused: Decodable, Hashable, Sendable {
    case unknownDevice(DeviceKey)
    case unchanged(String)

    package init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "unknown_device": self = .unknownDevice(try tagged.value())
        case "unchanged": self = .unchanged(try tagged.value())
        default: throw tagged.unknown("refusal to change the pool")
        }
    }
}

/// What stopped what the phone was asked to do (`koyo_phone::PhoneError`), by its case.
package enum PhoneError: Decodable, Hashable, Sendable {
    /// Nothing answered at the address in time: the host is off, or Tailscale isn't connected.
    case unreachable(address: String, detail: String)
    case wire(Behind)
    case wrongKey(expected: DeviceKey, found: DeviceKey)
    case badProof
    case refused(Refusal)
    case asked(AskRefused)
    case unknownDevice(DeviceKey)
    case notAHost(DeviceKey)
    case noHost
    /// No Mac of the pool holds the project of a worktree on that host, a server's: it has no
    /// layout, and its sessions stand alone.
    case noMac(DeviceKey)
    case noAnswer
    case service(Service, detail: String)
    /// A Mac's app refused what it was asked, as it says it.
    case app(AppRefusal)
    /// A code that doesn't read as one.
    case code(String)
    case file(String)
    case notAttached(String)
    case noKey(String)
    case request(String)
    case failed(String)

    private struct Unreachable: Decodable {
        let address: String
        let detail: String
    }
    private struct WrongKey: Decodable {
        let expected: DeviceKey
        let found: DeviceKey
    }
    private struct ServiceFailed: Decodable {
        let service: Service
        let detail: String
    }

    package init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "unreachable":
            let fields = try tagged.value(Unreachable.self)
            self = .unreachable(address: fields.address, detail: fields.detail)
        case "wire": self = .wire(try tagged.value())
        case "wrong_key":
            let fields = try tagged.value(WrongKey.self)
            self = .wrongKey(expected: fields.expected, found: fields.found)
        case "bad_proof": self = .badProof
        case "refused": self = .refused(try tagged.value())
        case "asked": self = .asked(try tagged.value())
        case "unknown_device": self = .unknownDevice(try tagged.value())
        case "not_a_host": self = .notAHost(try tagged.value())
        case "no_host": self = .noHost
        case "no_mac": self = .noMac(try tagged.value())
        case "no_answer": self = .noAnswer
        case "service":
            let fields = try tagged.value(ServiceFailed.self)
            self = .service(fields.service, detail: fields.detail)
        case "app": self = .app(try tagged.value())
        case "code": self = .code(try tagged.value())
        case "file": self = .file(try tagged.value())
        case "not_attached": self = .notAttached(try tagged.value())
        case "no_key": self = .noKey(try tagged.value())
        case "request": self = .request(try tagged.value())
        case "failed": self = .failed(try tagged.value())
        default: throw tagged.unknown("error")
        }
    }
}
