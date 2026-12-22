import Testing

@testable import KoyoKit
@testable import KoyoWire

/// How near its end an account's week is, as the Mac says it: its ring reads Google's against a
/// line of its own, its panel every account's against the same.
@MainActor
struct UsageLevelTests {
    @Test func aRingReadsGooglesWeekAgainstALineOfItsOwn() {
        #expect(AccountsButton.level(92, of: .antigravity) == .near)
        #expect(AccountsButton.level(92, of: .claude) == .over)
        #expect(UsageLevel(92) == .over, "the panel's, whoever's")
        #expect(AccountsButton.level(79, of: .antigravity) == .calm)
        #expect(AccountsButton.level(nil, of: nil) == .unknown)
    }
}
