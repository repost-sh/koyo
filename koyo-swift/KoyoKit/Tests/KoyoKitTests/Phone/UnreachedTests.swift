import Foundation
import Testing

@testable import KoyoPhone
@testable import KoyoWire

/// Why hosts are out of reach: this phone off Tailscale, or hosts that don't answer.
@MainActor
struct UnreachedTests {
    private func phone(onTailscale: Bool) -> Phone {
        let phone = Phone(
            folder: URL.temporaryDirectory.appending(path: UUID().uuidString),
            name: "iPhone",
            release: "0.1.0",
            commit: "",
            clock: ContinuousClock(),
            looksForTailscale: { onTailscale }
        )
        phone.lookForTailscale()
        return phone
    }

    private func host(_ state: DeviceState, at address: String = "100.101.102.103:6278") -> Device {
        Device(
            key: DeviceKey(hex: String(repeating: "07", count: 32)),
            name: "koyo-macbook",
            address: address,
            build: Build(release: "0.1.0", commit: ""),
            system: .macOS,
            state: state,
            services: [:]
        )
    }

    @Test func offTailscaleIsKnownBeforeACallFails() {
        let off = phone(onTailscale: false)
        #expect(off.unreached([host(.reconnecting)])?.withoutTailscale == true)
        #expect(off.unreached([host(.connected)]) == nil)
        let near = host(.reconnecting, at: "192.168.1.20:6278")
        #expect(off.unreached([near]) == nil, "a host on the phone's own network may answer")
    }

    @Test func aHostThatDoesntAnswerIsOutOfReachOnceACallFailed() {
        let on = phone(onTailscale: true)
        #expect(on.unreached([host(.reconnecting)]) == nil)
        #expect(on.unreached([host(.offline)])?.withoutTailscale == false)
        #expect(on.unreached([host(.offline), host(.connected)]) == nil, "another is there")
        #expect(on.unreached([host(.setUpAgain)]) == nil)
        #expect(on.unreached([]) == nil)
    }

    @Test(arguments: [
        ("100.64.0.1:6278", true), ("100.127.9.9:6278", true), ("100.128.0.1:6278", false),
        ("[fd7a:115c:a1e0::1]:6278", true), ("[fd00::1]:6278", false),
        ("mac.tail1234.ts.net:6278", true), ("192.168.1.20:6278", false),
    ])
    func anAddressIsTailscales(_ address: String, given: Bool) {
        #expect(Tailscale.reaches(address) == given)
    }
}
