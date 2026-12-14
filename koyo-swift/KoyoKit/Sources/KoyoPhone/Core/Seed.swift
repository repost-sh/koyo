import Foundation
import Security

/// The phone's key, kept as the 32-byte seed the core makes it from (`docs/remote.md` 4): a
/// Keychain generic password of this device only, never synchronised, since the Secure Enclave
/// holds no Ed25519 key. Made at first launch, forgotten when this phone is removed from the
/// pool, after which a new one joins anew.
enum Seed {
    struct KeychainFailure: Error, CustomStringConvertible {
        let status: OSStatus
        var description: String {
            let message =
                SecCopyErrorMessageString(status, nil).map { $0 as String } ?? "no message"
            return "the Keychain said \(status): \(message)"
        }
    }

    private static var base: [CFString: Any] {
        [
            kSecClass: kSecClassGenericPassword,
            kSecAttrService: "codes.koyo.phone",
            kSecAttrAccount: "device-key",
            kSecAttrSynchronizable: false,
        ]
    }

    /// The seed kept, or a new one, kept from now on.
    static func current() throws -> Data {
        var query = base
        query[kSecReturnData] = true
        query[kSecMatchLimit] = kSecMatchLimitOne
        var found: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &found)
        if status == errSecSuccess, let seed = found as? Data, seed.count == 32 {
            return seed
        }
        guard status == errSecItemNotFound else { throw KeychainFailure(status: status) }
        return try make()
    }

    private static func make() throws -> Data {
        var seed = Data(count: 32)
        let made = seed.withUnsafeMutableBytes { bytes in
            guard let start = bytes.baseAddress else { return errSecAllocate }
            return SecRandomCopyBytes(kSecRandomDefault, bytes.count, start)
        }
        guard made == errSecSuccess else { throw KeychainFailure(status: made) }
        var item = base
        item[kSecValueData] = seed
        item[kSecAttrAccessible] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(item as CFDictionary, nil)
        guard status == errSecSuccess else { throw KeychainFailure(status: status) }
        return seed
    }

    /// Forgets the seed: this phone was removed, and its key is never admitted again.
    static func forget() throws {
        let status = SecItemDelete(base as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw KeychainFailure(status: status)
        }
    }
}
