import Foundation
import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// The home's search as the navigator keeps it: let go of, it stays open while it holds words and
/// closes while it holds none; put away, by Settings or at once, its words go with it.
@MainActor
struct NavigatorTests {
    private func scratchPhone() -> Phone {
        Phone(
            folder: URL.temporaryDirectory.appending(path: UUID().uuidString),
            name: "iPhone",
            release: "0.1.0",
            commit: String(repeating: "0", count: 40),
            clock: ContinuousClock()
        )
    }

    @Test func searchBlurKeepsNonEmptyQueryAndClosesEmptySearchWhileDismissClearsBoth() {
        let phone = scratchPhone()
        let navigator = Navigator(phone: phone)
        navigator.searching = true
        navigator.blurSearch()
        #expect(!navigator.searching)

        navigator.searching = true
        navigator.query = "koyo"
        navigator.blurSearch()
        #expect(navigator.searching && navigator.query == "koyo")

        navigator.settings = true
        #expect(!navigator.searching && navigator.query.isEmpty)
        navigator.settings = false

        navigator.searching = true
        navigator.query = "koyo"
        navigator.dismissSearch()
        #expect(!navigator.searching && navigator.query.isEmpty)
    }
}
