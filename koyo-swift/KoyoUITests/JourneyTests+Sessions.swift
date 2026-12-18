import XCTest

/// A chat and a terminal, each made from the host's menu, worked and left.
extension JourneyTests {
    /// A chat made in main, ready to type, as the message typed at once shows: it shows sent, and
    /// so does the fake agent's answer to it; what's sent while the agent works waits its turn;
    /// then back home.
    func chats() throws {
        try make("New Chat")
        let composer = app.textFields[Shown.composer]
        XCTAssertTrue(composer.waitForExistence(timeout: wait))
        composer.typeText("Is it on?")
        app.buttons["Send"].tap()
        XCTAssertTrue(
            app.staticTexts["You said: Is it on?"].waitForExistence(timeout: wait),
            "the agent didn't answer the message sent"
        )
        XCTAssertTrue(app.staticTexts["Is it on?"].exists, "the message sent doesn't show")
        try queues(from: composer)
        homeBack.tap()
    }

    /// A message sent while the agent works, which the fake agent does for a few seconds when
    /// asked for its markdown, waits in the chat's queue, where a stop of the turn holds it: the
    /// composer offers to send what waits, a long touch on it opens its menu, it's changed where
    /// it shows, and once it's let go it's answered as changed in a turn of its own, which a
    /// message that joined the turn at work never is.
    private func queues(from composer: XCUIElement) throws {
        send("Show your markdown", from: composer)
        send("Is it held?", from: composer)
        app.buttons["Stop"].tap()
        let sendHeld = app.buttons["queue-send"]
        XCTAssertTrue(
            sendHeld.waitForExistence(timeout: wait),
            "the composer doesn't offer to send what the stop left waiting"
        )
        app.staticTexts["Is it held?"].press(forDuration: 1)
        let edit = app.buttons["Edit"]
        XCTAssertTrue(
            edit.waitForExistence(timeout: wait),
            "a long touch on the waiting message doesn't open what's done with it"
        )
        edit.tap()
        let changing = app.textFields["queued-edit"]
        XCTAssertTrue(changing.waitForExistence(timeout: wait))
        changing.typeText(" Still?")
        app.buttons["Save"].tap()
        XCTAssertTrue(
            app.staticTexts["Is it held? Still?"].waitForExistence(timeout: wait),
            "the waiting message doesn't say what it was changed to"
        )
        sendHeld.tap()
        XCTAssertTrue(
            app.staticTexts["You said: Is it held? Still?"].waitForExistence(timeout: wait),
            "the message the queue held wasn't answered once it was let go"
        )
    }

    /// Types `text` into `composer`, touched first as sending lets the keyboard go, and sends it.
    private func send(_ text: String, from composer: XCUIElement) {
        composer.tap()
        composer.typeText(text)
        app.buttons["Send"].tap()
    }

    /// A terminal made in main: a command typed runs in its shell, and what it prints shows;
    /// then back home.
    func types() throws {
        try make("New Terminal")
        let screen = app.textViews["terminal"]
        XCTAssertTrue(screen.waitForExistence(timeout: wait))
        screen.typeText("echo koyo-$((40+2))\n")
        try expect(screen, shows: "koyo-42")
        homeBack.tap()
    }
}
