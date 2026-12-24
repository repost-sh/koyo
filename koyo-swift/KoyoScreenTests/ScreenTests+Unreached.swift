import SwiftUI
import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// The pill while hosts are out of reach: that the phone isn't on Tailscale, or that a host doesn't
/// answer.
extension ScreenTests {
    @Test func homeOffTailscale() async throws {
        let offline = try Given.offline(at: "100.101.102.103:6278")
        let phone = Given.phone(taking: try Given.home() + [offline], onTailscale: false)
        try await Screen.check("home-off-tailscale", HomeView(phone: phone).environment(phone))
    }

    @Test func homeUnreached() async throws {
        let phone = Given.phone(taking: try Given.home() + [try Given.offline()])
        try await Screen.check("home-unreached", HomeView(phone: phone).environment(phone))
    }

    /// A chat's screen, the pill under its header.
    @Test func chatUnreached() async throws {
        let phone = Given.phone(taking: try Given.home() + [try Given.offline()])
        let (host, chat, _) = try Given.sessions(of: try Given.listed())
        let navigator = Navigator(phone: phone)
        navigator.open(.chat(host, ChatRef(id: chat.id, made: false)))
        try await Screen.check(
            "chat-unreached",
            HomeStack(navigator: navigator).environment(phone)
        )
    }
}
