import UIKit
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

    /// A message sent while the agent works, which the fake agent does until the turn is stopped
    /// when asked to, however long typing the message takes, waits in the chat's queue, where a
    /// stop of the turn holds it: the composer offers to send what waits; a long touch on it while
    /// the keyboard is up opens its menu, the keyboard staying up and the message where it was;
    /// it's changed where it shows, and once it's let go it's answered as changed in a turn of its
    /// own, which a message that joined the turn at work never is.
    private func queues(from composer: XCUIElement) throws {
        send("Work until stopped", from: composer)
        send("Is it held?", from: composer)
        app.buttons["Stop"].tap()
        let sendHeld = app.buttons["queue-send"]
        XCTAssertTrue(
            sendHeld.waitForExistence(timeout: wait),
            "the composer doesn't offer to send what the stop left waiting"
        )
        composer.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: wait))
        let waiting = app.descendants(matching: .any)["queued-message"]
        XCTAssertTrue(waiting.waitForExistence(timeout: wait), "the waiting message doesn't show")
        waiting.press(forDuration: 1)
        let edit = app.buttons["Edit"]
        XCTAssertTrue(
            edit.waitForExistence(timeout: wait),
            "a long touch on the waiting message doesn't open what's done with it"
        )
        XCTAssertTrue(
            app.keyboards.firstMatch.exists,
            "a long touch on the waiting message put the keyboard away"
        )
        XCTAssertTrue(
            holds(still: edit),
            "what's done with the waiting message moved under the finger"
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

    /// Whether `element` stays where it shows for as long as the keyboard takes to go, as a menu
    /// does that nothing moves under.
    private func holds(still element: XCUIElement) -> Bool {
        let moves = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "frame != %@", NSValue(cgRect: element.frame)),
            object: element
        )
        return XCTWaiter().wait(for: [moves], timeout: 2) == .timedOut
    }

    /// Types `text` into `composer`, touched first as sending lets the keyboard go, and sends it.
    private func send(_ text: String, from composer: XCUIElement) {
        composer.tap()
        composer.typeText(text)
        app.buttons["Send"].tap()
    }

    /// A terminal made in main, which opens with the keyboard down: touched, it takes the
    /// keyboard, a command typed runs in its shell, and what it prints shows; then back home.
    func types() throws {
        try make("New Terminal")
        let screen = app.textViews["terminal"]
        XCTAssertTrue(screen.waitForExistence(timeout: wait))
        XCTAssertFalse(app.keyboards.firstMatch.exists, "a terminal opens with the keyboard down")
        screen.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: wait))
        screen.typeText("echo koyo-$((40+2))\n")
        try expect(screen, shows: "koyo-42")
        homeBack.tap()
    }
}
