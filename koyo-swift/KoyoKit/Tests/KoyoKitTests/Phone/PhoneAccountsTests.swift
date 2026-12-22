import Foundation
import Testing

@testable import KoyoPhone
@testable import KoyoWire

/// The accounts the home shows: the picked Mac's while it has some, else the first's that has.
@MainActor
struct PhoneAccountsTests {
    @Test func theAccountsShownAreThePickedMacsOrTheFirsts() throws {
        let phone = Phone(
            folder: URL.temporaryDirectory.appending(path: UUID().uuidString),
            name: "iPhone",
            release: "0.1.0",
            commit: String(repeating: "0", count: 40),
            clock: ContinuousClock()
        )
        let update = try Fixtures.decode(Update.self, "update-accounts.json")
        guard case .accounts(let mac, let listed) = update else {
            Issue.record("the accounts read as another")
            return
        }
        #expect(phone.accountsMac(near: mac) == nil)
        let other = DeviceKey(hex: String(repeating: "0", count: 64))
        phone.take(.update(update))
        phone.take(.update(.accounts(host: other, accounts: [])))
        #expect(phone.accountsMac(near: nil) == mac)
        #expect(phone.accountsMac(near: other) == mac, "the one picked has none")
        #expect(phone.accounts[mac] == listed)
        phone.take(.update(.accounts(host: other, accounts: listed)))
        #expect(phone.accountsMac(near: nil) == other && phone.accountsMac(near: mac) == mac)
    }
}
