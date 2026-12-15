import Foundation

/// What stopped what the phone was asked to do (`koyo_phone::PhoneError`), by its case.
package enum PhoneError: Decodable, Hashable, Sendable {
    /// Nothing answered at the address in time: the host is off, or Tailscale isn't connected.
    case unreachable(address: String, detail: String)
    /// The host at a member's address proved another key: it was set up again.
    case wrongKey(expected: DeviceKey, found: DeviceKey)
    /// The host at a code's address didn't prove it knew the code.
    case badProof
    /// The host refused, as it says: the code, what it was asked of the pool, or this phone.
    case refused(PoolFailure)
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
        case "wrong_key":
            let fields = try tagged.value(WrongKey.self)
            self = .wrongKey(expected: fields.expected, found: fields.found)
        case "bad_proof": self = .badProof
        case "refused": self = .refused(try tagged.value())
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
