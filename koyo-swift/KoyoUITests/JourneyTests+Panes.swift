import XCTest

/// A Mac's layout on the phone, its app the host's stand-in (`phone_host serve`).
extension JourneyTests {
    /// A terminal made here, then shown by the Mac in a tab of its own: its page is that tab's,
    /// its `+` splitting the pane shown. The Mac splits the tab and the strip shows both panes;
    /// the phone splits it with a new terminal, which the Mac hears from this phone, and moves
    /// to it; a swipe back to the first tells the Mac nothing. The pane closed, said with Undo,
    /// and brought back with it; the tab moved right; then closed, and its terminals closed as
    /// sessions on another device.
    func panes(_ look: String) throws {
        let listed = listed(Shown.terminalPrefix)
        let before = listed.count
        try make("New Terminal")
        let screen = app.textViews["terminal"]
        XCTAssertTrue(screen.waitForExistence(timeout: wait))
        app.navigationBars.buttons.firstMatch.tap()
        let made = listed.element(boundBy: before)
        XCTAssertTrue(made.waitForExistence(timeout: wait))
        let first = named(made, after: Shown.terminalPrefix)
        XCTAssertEqual(try ask("mac-tab \(first)"), "shown")
        made.tap()
        let split = app.buttons["split-pane"]
        XCTAssertTrue(split.waitForExistence(timeout: wait), "the page isn't the Mac's tab")
        let mine = "first-42-\(look)"
        screen.typeText("echo first-$((40+2))-\(look)\n")
        try expect(screen, shows: mine)
        XCTAssertEqual(try ask("mac-split"), "split")
        try expect(pane(1, of: 2), selected: true)
        try shoot("13-panes-mac-split")

        split.tap()
        let splitting = try heard("pane_split")
        XCTAssertEqual(splitting.input["kind"] as? String, "terminal")
        XCTAssertEqual(splitting.input["edge"] as? String, "right")
        XCTAssertTrue(splitting.caller.hasPrefix("Device("), "the Mac heard \(splitting.caller)")
        let second = try XCTUnwrap(splitting.input["terminal"] as? String)
        try expect(pane(2, of: 3), selected: true)
        try expect(screen, leaves: mine)
        screen.typeText("echo split-$((40+2))-\(look)\n")
        try expect(screen, shows: "split-42-\(look)")
        try shoot("13-panes-split")

        screen.swipeRight()
        try expect(pane(1, of: 3), selected: true)
        try expect(screen, shows: mine)
        try shoot("13-panes-swiped")
        XCTAssertTrue(
            try ask("mac-heard pane_focus").hasPrefix("failed"),
            "a swipe told the Mac which pane shows"
        )

        try choose("Close Pane")
        let undo = app.buttons["undo-close"]
        XCTAssertTrue(undo.waitForExistence(timeout: wait), "the close isn't said with Undo")
        try expect(pane(1, of: 2), selected: true)
        try shoot("13-pane-closed")
        undo.tap()
        try expect(pane(1, of: 3), selected: true)
        let closing = try heard("pane_close")
        XCTAssertNotNil(closing.input["pane"] as? Int)
        XCTAssertNotEqual(
            closing.input["discard"] as? Bool,
            true,
            "the close stopped chats at work no one was asked about"
        )
        XCTAssertNotNil(try heard("tab_reopen").input["closed"] as? Int)

        try choose("Move Tab", then: "Move Right")
        XCTAssertEqual(try heard("tab_move").input["to"] as? Int, 1)

        try choose("Close Tab")
        XCTAssertTrue(app.staticTexts["Tab Closed"].waitForExistence(timeout: wait))
        XCTAssertTrue(split.waitForNonExistence(timeout: wait), "the closed tab's `+` splits")
        try shoot("13-tab-closed")
        XCTAssertNotNil(try heard("tab_close").input["pane"] as? Int)

        XCTAssertEqual(try ask("close-terminal \(first)"), "closed")
        XCTAssertEqual(try ask("close-terminal \(second)"), "closed")
        XCTAssertTrue(home.waitForExistence(timeout: wait))
        XCTAssertTrue(made.waitForNonExistence(timeout: wait), "the terminals closed are listed")
    }

    /// The pane strip's glyph of the pane `at` of `count`, from 1.
    private func pane(_ at: Int, of count: Int) -> XCUIElement {
        app.buttons["Pane \(at) of \(count)"]
    }

    /// `item` of the session's menu, or of the menu `item` opens, `then`.
    private func choose(_ item: String, then: String? = nil) throws {
        app.buttons["session-menu"].tap()
        let chosen = app.buttons[item].firstMatch
        XCTAssertTrue(chosen.waitForExistence(timeout: wait), "the menu has no \(item)")
        chosen.tap()
        if let then {
            let next = app.buttons[then].firstMatch
            XCTAssertTrue(next.waitForExistence(timeout: wait), "\(item) has no \(then)")
            next.tap()
        }
    }

    /// What the Mac's app was asked last of `operation`, and by whom.
    private func heard(_ operation: String) throws -> (input: [String: Any], caller: String) {
        let said = try ask("mac-heard \(operation)")
        let read = try JSONSerialization.jsonObject(with: Data(said.utf8)) as? [String: Any]
        let call = try XCTUnwrap(read, "the Mac wasn't asked \(operation): \(said)")
        return (
            try XCTUnwrap(call["input"] as? [String: Any], "no input in \(said)"),
            try XCTUnwrap(call["caller"] as? String, "no caller in \(said)")
        )
    }

    /// Waits until the terminal live on the page no longer shows a line that is `line` alone,
    /// as once another terminal is.
    private func expect(_ screen: XCUIElement, leaves line: String) throws {
        let gone = NSPredicate { element, _ in
            !(((element as? any XCUIElementAttributes)?.value as? String)?
                .split(separator: "\n")
                .contains { $0.trimmingCharacters(in: .whitespaces) == line } ?? false)
        }
        wait(for: [expectation(for: gone, evaluatedWith: screen)], timeout: wait)
    }

    /// Waits until `element` exists and is selected, or not.
    private func expect(_ element: XCUIElement, selected: Bool) throws {
        let selectedNow = NSPredicate(
            format: "exists == true AND isSelected == %@",
            NSNumber(value: selected)
        )
        let waited = XCTWaiter.wait(
            for: [XCTNSPredicateExpectation(predicate: selectedNow, object: element)],
            timeout: wait
        )
        XCTAssertEqual(
            waited,
            .completed,
            "\(element) didn't become \(selected ? "selected" : "unselected")"
        )
    }
}
