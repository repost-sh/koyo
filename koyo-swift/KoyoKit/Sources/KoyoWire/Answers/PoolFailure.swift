import Foundation

/// Why a host refused, as it says it (`koyo_pool_api::Failure`): what kind, which the phone acts
/// on, its sentence, and whether the same may work later.
package struct PoolFailure: Decodable, Hashable, Sendable {
    package let code: PoolErrorCode
    package let message: String
    package let retryable: Bool

    package init(code: PoolErrorCode, message: String, retryable: Bool) {
        self.code = code
        self.message = message
        self.retryable = retryable
    }
}

/// What kind of refusal (`koyo_pool_api::ErrorCode`), and what it names.
package enum PoolErrorCode: Decodable, Hashable, Sendable {
    case noNetwork, off, notAHost, noStayAwake, noCode, unknownDevice, noContents
    case notInPool, codeRefused, poolFull, notSaved, `internal`, updating
    /// The host at a member's address proved another key.
    case wrongKey(found: DeviceKey)
    /// A member's address didn't answer.
    case unreachable(address: String)
    /// The daemon that serves the package didn't take the call.
    case serviceDown(package: String)

    private struct Found: Decodable { let found: DeviceKey }
    private struct Address: Decodable { let address: String }
    private struct Package: Decodable { let package: String }

    package init(from decoder: any Decoder) throws {
        let tagged = try Tagged(from: decoder)
        switch tagged.name {
        case "no_network": self = .noNetwork
        case "off": self = .off
        case "not_a_host": self = .notAHost
        case "no_stay_awake": self = .noStayAwake
        case "no_code": self = .noCode
        case "unknown_device": self = .unknownDevice
        case "no_contents": self = .noContents
        case "not_in_pool": self = .notInPool
        case "code_refused": self = .codeRefused
        case "pool_full": self = .poolFull
        case "not_saved": self = .notSaved
        case "internal": self = .internal
        case "updating": self = .updating
        case "wrong_key": self = .wrongKey(found: try tagged.value(Found.self).found)
        case "unreachable": self = .unreachable(address: try tagged.value(Address.self).address)
        case "service_down": self = .serviceDown(package: try tagged.value(Package.self).package)
        default: throw tagged.unknown("refusal")
        }
    }
}
