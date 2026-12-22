import Foundation
import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// A pinch turns a terminal's font size a whole point at a time, and the size it comes to is that
/// terminal's alone, for as long as it runs.
@MainActor
struct FontPinchTests {
    private let host = DeviceKey(hex: String(repeating: "07", count: 32))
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

    @Test func aPinchComesToWholeSizesAndHoldsEachPastHalfwayToTheNext() {
        var pinch = FontPinch(from: 10)
        let came = [1.05, 1.07, 1.05, 1.03, 0.8].map { pinch.spread(to: $0) }
        #expect(came == [nil, 11, nil, 10, 8])
    }

    @Test func turningBackPastAnEndOfTheSizesChangesTheSizeAtOnce() {
        var pinch = FontPinch(from: 10)
        #expect(pinch.spread(to: 0.1) == 4)
        #expect(pinch.spread(to: 0.12) == 5)
    }

    @Test func aPinchedSizeIsOneTerminalsUntilItCloses() {
        let pinched = TerminalSession(phone: phone, host: host, terminal: "term_1")
        let beside = TerminalSession(phone: phone, host: host, terminal: "term_2")
        pinched.fontSize = 8
        #expect(beside.fontSize == nil)
        let again = TerminalSession(phone: phone, host: host, terminal: "term_1")
        #expect(again.fontSize == 8, "its page opened again shows it in the size it was left")
        phone.take(.update(.terminalClosed(host: host, terminal: "term_1")))
        #expect(again.fontSize == nil)
    }

    @Test func aTerminalNoLongerListedLosesItsSizeAndTheOthersKeepTheirs() {
        let gone = TerminalSession(phone: phone, host: host, terminal: "term_1")
        let kept = TerminalSession(phone: phone, host: host, terminal: "term_2")
        gone.fontSize = 8
        kept.fontSize = 8
        phone.forgetScreens(on: host, besides: [kept.key])
        #expect(gone.fontSize == nil && kept.fontSize == 8)
    }
}
