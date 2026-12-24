import SwiftUI
import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// A chat and a terminal while the phone calls their host again: the home's pill says so over
/// each, which stays where it is under it.
extension ScreenTests {
    @Test func chatReconnecting() async throws {
        let phone = Given.phone(taking: try Given.home())
        let session = try await Given.chat(on: phone, as: "update-thread-work")
        phone.take(.update(try Given.reconnecting()))
        try await Screen.check("chat-reconnecting", Self.page(of: session, on: phone))
    }

    @Test func terminalReconnecting() async throws {
        let phone = Given.phone(taking: try Given.home() + [try Given.reconnecting()])
        let (page, terminal) = try Self.terminalPage(on: phone)
        phone.take(
            .update(
                .terminalLink(host: terminal.host, terminal: terminal.terminal, attached: false)
            )
        )
        try await Screen.check("terminal-reconnecting", page)
    }
}
