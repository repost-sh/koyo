import Foundation
import Testing

@testable import KoyoPhone
@testable import KoyoWire

/// The screens are drawn in a Mac's colour theme, as the core hands it on, and in Koyo's own
/// before one comes.
@MainActor
struct PhoneLooksTests {
    private let phone = Phone(
        folder: URL.temporaryDirectory.appending(
            path: UUID().uuidString,
            directoryHint: .isDirectory
        ),
        name: "iPhone",
        release: "0.1.0",
        commit: String(repeating: "0", count: 40),
        clock: ContinuousClock()
    )

    @Test func koyosOwnThemesAreGitHubDarkAndKansoPearl() throws {
        let own = try PhoneCore.ownTheme()
        #expect(own.dark.colors.background == RGB(red: 0x0D, green: 0x11, blue: 0x17))
        #expect(own.dark.ui.accent == RGB(red: 0xF7, green: 0x81, blue: 0x66))
        #expect(own.light.colors.background == RGB(red: 0xF2, green: 0xF1, blue: 0xEF))
        #expect(own.light.colors.palette.count == 16)
    }

    @Test func aMacsThemeIsTheScreensAndItsTerminals() throws {
        guard case .look(let host, let look) = try Fixtures.decode(Update.self, "update-look.json")
        else {
            Issue.record("the look read as another")
            return
        }
        #expect(phone.theme(near: host) == nil)
        phone.take(.update(.look(host: host, look: look)))
        #expect(phone.theme(near: host) == look)
        #expect(phone.theme(near: nil) == look)
        #expect(phone.theme(of: host) == look)
        phone.dark = false
        #expect(phone.terminalColors(of: host) == look.light.colors)
    }
}
