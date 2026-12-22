import XCTest

/// The Mac's accounts switched between.
extension JourneyTests {
    /// The Mac's app starts, which the phone hears of on its own: its accounts' button comes to the
    /// home's bar, opens them, and a tap on the one not in use makes it that, as the Mac says.
    func switchesAccounts() throws {
        waitForList()
        let accounts = app.buttons["accounts"]
        XCTAssertFalse(accounts.exists, "accounts show before the Mac's app runs")
        _ = try ask("look dracula-default github-light")
        XCTAssertTrue(accounts.waitForExistence(timeout: wait), "the Mac's accounts don't show")
        accounts.tap()
        let other = app.descendants(matching: .any)["account-bob@example.com"]
        XCTAssertTrue(other.waitForExistence(timeout: wait), "the accounts don't open")
        XCTAssertNotEqual(other.value as? String, "In use")
        other.tap()
        let inUse = NSPredicate(format: "value == %@", "In use")
        let waited = XCTWaiter.wait(
            for: [XCTNSPredicateExpectation(predicate: inUse, object: other)],
            timeout: wait
        )
        XCTAssertEqual(waited, .completed, "the account tapped isn't the one in use")
    }
}
