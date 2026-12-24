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
        try showsPictures(from: composer)
        try showsADrawnPicture(from: composer)
        try includesAPicture(from: composer)
        try attaches(to: composer)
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

    /// The pictures the fake agent's tools give back show small in the chat, read from the host; one
    /// touched opens whole, a swipe goes to the next and back, and a drag down closes it unless it's
    /// zoomed, when it moves the picture.
    private func showsPictures(from composer: XCUIElement) throws {
        send("Show your pictures", from: composer)
        let small = app.buttons.matching(identifier: "chat-picture")
        XCTAssertTrue(
            small.element(boundBy: 2).waitForExistence(timeout: wait),
            "the pictures the agent's tools gave back don't show"
        )
        keep("chat-pictures")
        small.element(boundBy: 0).tap()
        let first = app.images["ledger-before.png"]
        XCTAssertTrue(first.waitForExistence(timeout: wait), "the picture touched doesn't open")
        XCTAssertTrue(shows("1 of 3"))
        keep("picture-open")
        first.tap()
        let back = app.buttons["close-picture"]
        XCTAssertTrue(
            back.waitForNonExistence(timeout: wait) && first.exists,
            "a touch on the picture doesn't leave it alone"
        )
        keep("picture-alone")
        first.tap()
        XCTAssertTrue(
            back.waitForExistence(timeout: wait),
            "another touch doesn't bring what's over it back"
        )
        app.swipeLeft()
        XCTAssertTrue(
            shows("2 of 3"),
            "a swipe doesn't go to the next picture"
        )
        XCTAssertTrue(app.images["ledger-after.png"].waitForExistence(timeout: wait))
        keep("picture-swiped")
        app.buttons.matching(identifier: "strip-picture").element(boundBy: 2).tap()
        XCTAssertTrue(shows("3 of 3"), "a touch on the strip doesn't go to its picture")
        sharesPicture()
        app.swipeRight()
        XCTAssertTrue(shows("2 of 3"))
        app.collectionViews["picture-strip"].swipeLeft()
        XCTAssertTrue(shows("3 of 3"), "dragging the strip doesn't go through the pictures")
        app.swipeRight()
        XCTAssertTrue(shows("2 of 3"))
        app.swipeRight()
        XCTAssertTrue(shows("1 of 3"))
        first.doubleTap()
        app.swipeDown()
        XCTAssertTrue(first.exists, "a drag down a zoomed picture closes it")
        first.doubleTap()
        let middle = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        middle.press(
            forDuration: 0.05,
            thenDragTo: middle.withOffset(CGVector(dx: 0, dy: 60)),
            withVelocity: .slow,
            thenHoldForDuration: 1
        )
        XCTAssertTrue(
            app.buttons["close-picture"].waitForExistence(timeout: wait) && first.exists,
            "a picture let go early closes"
        )
        middle.press(
            forDuration: 0.05,
            thenDragTo: middle.withOffset(CGVector(dx: 30, dy: 220)),
            withVelocity: .slow,
            thenHoldForDuration: 1
        )
        XCTAssertTrue(
            first.waitForNonExistence(timeout: wait),
            "a drag down doesn't close the picture"
        )
        XCTAssertTrue(composer.waitForExistence(timeout: wait))
        app.buttons["session-menu"].tap()
        app.buttons["Media"].tap()
        let library = app.collectionViews["picture-library"].buttons.matching(
            identifier: "chat-picture"
        )
        XCTAssertTrue(
            library.element(boundBy: 2).waitForExistence(timeout: wait),
            "the chat's library doesn't show every picture"
        )
        keep("library")
        library.element(boundBy: 2).tap()
        XCTAssertTrue(shows("3 of 3"))
        app.swipeRight()
        XCTAssertTrue(shows("2 of 3"))
        app.buttons["close-picture"].tap()
        XCTAssertTrue(app.buttons["close-library"].waitForExistence(timeout: wait))
        app.buttons["close-library"].tap()
        XCTAssertTrue(composer.waitForExistence(timeout: wait))
    }

    /// A picture the fake agent draws in a file and shows in its answer shows in the chat, large, and
    /// opens whole; so does a touch on the answer's link to it.
    private func showsADrawnPicture(from composer: XCUIElement) throws {
        send("Draw me a picture", from: composer)
        let small = app.buttons.matching(identifier: "chat-picture")
        XCTAssertTrue(
            small.element(boundBy: 3).waitForExistence(timeout: wait),
            "the answer's picture doesn't show"
        )
        let shown = try XCTUnwrap(
            small.allElementsBoundByIndex.first { $0.frame.width > 100 },
            "the answer's picture is no larger than those of its work"
        )
        XCTAssertFalse(
            app.links["A ledger, before"].exists,
            "the answer's picture shows as a link too"
        )
        keep("answer-picture")
        shown.tap()
        opensAndCloses("the answer's picture")
        let link = app.links["The file"].firstMatch
        link.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5))
            .withOffset(CGVector(dx: 12, dy: 0)).tap()
        opensAndCloses("the answer's link to its picture")
    }

    /// The picture the answer shows opened whole from `what`, and closed.
    private func opensAndCloses(_ what: String) {
        let whole = app.images["A ledger, before"]
        XCTAssertTrue(whole.waitForExistence(timeout: wait), "\(what) doesn't open it")
        XCTAssertTrue(shows("4 of 4"), "\(what) opens another picture")
        XCTAssertEqual(
            app.descendants(matching: .any)["picture-place"].label,
            "A ledger, before, ledger-before.png",
            "it isn't called what the answer calls it, over its file's name"
        )
        app.buttons["close-picture"].tap()
        XCTAssertTrue(whole.waitForNonExistence(timeout: wait))
    }

    /// Has the system's sheet share the picture that shows, and closes it once it's in place: the
    /// system draws it at the top of the screen first.
    private func sharesPicture() {
        app.buttons["share-picture"].tap()
        let sheet = app.otherElements["ActivityListView"]
        XCTAssertTrue(sheet.waitForExistence(timeout: wait), "the picture can't be shared")
        XCTAssertTrue(
            app.descendants(matching: .any)["Save Image"].firstMatch.waitForExistence(
                timeout: wait
            ),
            "the picture isn't shared as a picture"
        )
        keep("picture-shared")
        let close = app.buttons["header.closeButton"].firstMatch
        let lowered = NSPredicate { [app] _, _ in close.frame.minY > app.frame.height / 4 }
        let settled = XCTNSPredicateExpectation(predicate: lowered, object: nil)
        XCTAssertEqual(
            XCTWaiter.wait(for: [settled], timeout: wait),
            .completed,
            "the sheet stays at the top, where the system draws it first"
        )
        close.tap()
        XCTAssertTrue(sheet.waitForNonExistence(timeout: wait))
    }

    /// Whether the viewer comes to show the chat's picture at `place`, as "2 of 3".
    func shows(_ place: String) -> Bool {
        let shown = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "value == %@", place),
            object: app.descendants(matching: .any)["picture-place"]
        )
        return XCTWaiter().wait(for: [shown], timeout: wait) == .completed
    }

    /// Keeps what the phone shows in the test's results, as `name`.
    func keep(_ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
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

    /// Types `text` into `composer`, touched first for the keyboard, and sends it.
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
