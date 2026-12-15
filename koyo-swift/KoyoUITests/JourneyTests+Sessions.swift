import XCTest

/// A chat and a terminal, each made from the host's menu, worked and left.
extension JourneyTests {
    /// A chat made in main, ready to type, as the message typed at once shows: it shows sent, and
    /// so does the fake agent's answer to it; then back home.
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
        homeBack.tap()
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
