import KoyoWire

/// The accounts of the pool's Macs, which the phone shows the usage of and switches between as a
/// Mac's own window does.
extension Phone {
    /// Follows the accounts of the Mac `host`, then as they change there (`take`). Its failure,
    /// if it failed.
    package func followAccounts(on host: DeviceKey) async -> PhoneFailure? {
        await perform(.accounts(host: host))
    }

    /// Makes `account` the one its provider's chats run as, on the Mac `host`: a Claude account
    /// for every device of the pool. The Mac's accounts then say it, here and on every phone. Its
    /// failure, if it failed.
    package func pick(_ account: Account, on host: DeviceKey) async -> PhoneFailure? {
        await perform(.pickAccount(host: host, pick: account.pick))
    }

    /// The Mac whose accounts the home shows: `picked` while it has some, else the first that
    /// has, in the order of their keys; nil while none is known to.
    package func accountsMac(near picked: DeviceKey?) -> DeviceKey? {
        accounts.filter { !$0.value.isEmpty }.keys.near(picked)
    }
}
