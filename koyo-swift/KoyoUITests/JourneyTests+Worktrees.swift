import XCTest

/// A worktree made and deleted.
extension JourneyTests {
    /// A worktree made from the host's menu, from the branch picked at first, its name previewed
    /// as the branch it makes: a chat opens in it, as the Mac opens one, and the home lists it
    /// under its branch, its page beside main's in the overview. Then deleted from its header
    /// there, its branch with it as the host offers when nothing goes with it, its chat closed
    /// first: the home lists it no more.
    func worktrees(_ look: String) throws {
        let menu = app.buttons[Shown.hostMenu]
        XCTAssertTrue(menu.waitForExistence(timeout: wait))
        menu.tap()
        app.buttons["New Worktree"].firstMatch.tap()
        app.buttons["koyo"].firstMatch.tap()
        let name = app.textFields["new-worktree-name"]
        XCTAssertTrue(name.waitForExistence(timeout: wait))
        let create = app.buttons["new-worktree-create"]
        XCTAssertTrue(create.waitForExistence(timeout: wait))
        XCTAssertTrue(
            app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'main'")).firstMatch
                .isSelected,
            "the default branch isn't picked"
        )
        name.tap()
        name.typeText("phone \(look)")
        try expect(create, enabled: true)
        let previewed = app.staticTexts["new-worktree-branch"]
        XCTAssertTrue(previewed.waitForExistence(timeout: wait))
        let branch = previewed.label
        XCTAssertTrue(
            branch.hasSuffix("phone-\(look)"),
            "the name isn't previewed as the branch it makes"
        )
        try shoot("11-new-worktree")
        create.tap()
        let composer = app.textFields[Shown.composer]
        XCTAssertTrue(
            composer.waitForExistence(timeout: wait),
            "no chat opened in the worktree made"
        )
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(home.waitForExistence(timeout: wait))
        let header = app.descendants(matching: .any).matching(
            NSPredicate(format: "label == %@", branch)
        ).firstMatch
        XCTAssertTrue(header.waitForExistence(timeout: wait), "the worktree made isn't listed")
        let chat = listed(Shown.chatPrefix)
            .firstMatch
        XCTAssertTrue(chat.waitForExistence(timeout: wait))
        try pagesAcross(look)

        header.press(forDuration: 1)
        app.buttons["Delete Worktree"].firstMatch.tap()
        let confirm = app.buttons["delete-worktree-confirm"]
        XCTAssertTrue(confirm.waitForExistence(timeout: wait))
        try expect(confirm, enabled: true)
        XCTAssertTrue(
            app.staticTexts["Nothing uncommitted is lost."].exists,
            "Delete doesn't say what goes"
        )
        XCTAssertEqual(
            app.switches["delete-worktree-branch"].value as? String,
            "1",
            "the branch isn't offered to go along"
        )
        XCTAssertTrue(
            app.staticTexts["Every commit on it is on another branch too."].exists,
            "Delete branch has no note"
        )
        try shoot("12-delete-worktree")
        confirm.tap()
        XCTAssertTrue(confirm.waitForNonExistence(timeout: wait))
        XCTAssertTrue(
            header.waitForNonExistence(timeout: wait),
            "the worktree deleted is still listed"
        )
    }

    /// The overview of main's page, holding more than the screen shows, a chat, terminals and
    /// the tab, a terminal with a line typed in it, beside the worktree just made: a drag down
    /// scrolls the page; at its top, a swipe across from a terminal's card, from the chat's and
    /// from between cards each goes to the other page, and a swipe back to main; what's said in
    /// the chat elsewhere, and its answer, show on its card as they come; a drag up scrolls the
    /// page to the tab's card again, and a pinch open on it opens the tab, its line still there.
    /// What was made for it is closed after.
    func pagesAcross(_ look: String) throws {
        let chat = try ask("make-chat")
        let terminals = try (0..<3).map { _ in try ask("open-terminal") }
        try make("New Terminal")
        let screen = app.textViews["terminal"]
        XCTAssertTrue(screen.waitForExistence(timeout: wait))
        screen.typeText("echo tab-$((40+2))-\(look)\n")
        try expect(screen, shows: "tab-42-\(look)")
        screen.pinch(withScale: 0.3, velocity: -3)
        let worktree = app.staticTexts["switcher-worktree"]
        XCTAssertTrue(worktree.waitForExistence(timeout: wait), "a pinch didn't open the overview")
        try expect(worktree, says: "main")
        let ringed = app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH 'card-' AND selected == true")
        ).firstMatch
        XCTAssertTrue(ringed.waitForExistence(timeout: wait), "the tab's card isn't ringed")
        try shoot("13-overview-tall")
        let revealed = ringed.frame.minY
        drag(from: ringed.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)), by: 160)
        XCTAssertGreaterThan(ringed.frame.minY, revealed + 40, "a drag down didn't scroll the page")

        let middle = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45))
        let terminal = app.buttons["card-" + Shown.terminalPrefix + terminals[0]]
        let chatCard = app.buttons["card-" + Shown.chatPrefix + chat]
        let center = CGVector(dx: 0.5, dy: 0.5)
        let starts: [(String, () -> XCUICoordinate)] = [
            ("a terminal's card", { terminal.coordinate(withNormalizedOffset: center) }),
            ("the chat's card", { chatCard.coordinate(withNormalizedOffset: center) }),
            (
                "between cards",
                {
                    self.app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0))
                        .withOffset(CGVector(dx: 0, dy: chatCard.frame.midY))
                }
            ),
        ]
        for (what, start) in starts {
            drag(from: middle, by: 500)
            let from = start()
            from.press(
                forDuration: 0.05,
                thenDragTo: from.withOffset(CGVector(dx: -260, dy: 0)),
                withVelocity: .fast,
                thenHoldForDuration: 0
            )
            try expect(worktree, isNot: "main", "a swipe across from \(what) didn't turn the page")
            app.swipeRight()
            try expect(worktree, says: "main")
        }

        drag(from: middle, by: 500)
        let asked = "Is the card live \(look)?"
        XCTAssertEqual(try ask("say-chat \(chat) \(asked)"), "said")
        XCTAssertTrue(
            said(asked).waitForExistence(timeout: wait),
            "the chat's card doesn't show what was said in it elsewhere"
        )
        XCTAssertTrue(
            said("You said: \(asked)").waitForExistence(timeout: wait),
            "the chat's card doesn't show its answer"
        )
        try shoot("13-overview-chat-card")

        drag(from: middle, by: -500)
        XCTAssertLessThan(ringed.frame.minY, revealed + 40, "a drag up didn't scroll the page")
        ringed.pinch(withScale: 2.5, velocity: 3)
        XCTAssertTrue(
            ringed.waitForNonExistence(timeout: wait),
            "a pinch on the ringed card didn't open it"
        )
        try expect(screen, shows: "tab-42-\(look)")
        app.buttons["session-menu"].tap()
        app.buttons["Close Tab"].tap()
        XCTAssertTrue(home.waitForExistence(timeout: wait))
        XCTAssertEqual(try ask("close-chat \(chat)"), "closed")
        for handle in terminals {
            XCTAssertEqual(try ask("close-terminal \(handle)"), "closed")
        }
    }

    /// Drags a page of the overview `points` down from `start`, slowly and held before it lets
    /// go, so it doesn't glide on.
    func drag(from start: XCUICoordinate, by points: CGFloat) {
        start.press(
            forDuration: 0.05,
            thenDragTo: start.withOffset(CGVector(dx: 0, dy: points)),
            withVelocity: .slow,
            thenHoldForDuration: 0.3
        )
    }

    /// Waits until `element` says something other than `label`, which `what` says it didn't.
    func expect(_ element: XCUIElement, isNot label: String, _ what: String) throws {
        let other = NSPredicate(format: "label != %@", label)
        let waited = XCTWaiter.wait(
            for: [XCTNSPredicateExpectation(predicate: other, object: element)],
            timeout: wait
        )
        XCTAssertEqual(waited, .completed, what)
    }
}
