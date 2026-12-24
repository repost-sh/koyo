import XCTest

/// Pictures attached to a message and taken off it before it's sent.
extension JourneyTests {
    /// Three photos attached show small over the message; a long touch puts an × on each, which
    /// takes its photo off; one touched opens whole, among those left, where the bin takes it off
    /// and the other shows, and the last one binned closes the viewer.
    func attaches(to composer: XCUIElement) throws {
        try attach(3)
        let attached = app.buttons.matching(identifier: "attached-file")
        XCTAssertTrue(
            attached.element(boundBy: 2).waitForExistence(timeout: wait),
            "the photos attached don't show"
        )
        keep("attached")
        let crosses = app.buttons.matching(identifier: "remove-attached")
        XCTAssertFalse(crosses.firstMatch.exists)
        attached.element(boundBy: 0).press(forDuration: 1)
        XCTAssertTrue(
            crosses.element(boundBy: 2).waitForExistence(timeout: wait),
            "a long touch doesn't put an × on every photo"
        )
        XCTAssertFalse(app.buttons["close-picture"].exists, "a long touch opens the photo")
        keep("attached-removing")
        crosses.element(boundBy: 0).tap()
        XCTAssertTrue(
            attached.element(boundBy: 2).waitForNonExistence(timeout: wait),
            "the × doesn't take its photo off"
        )
        XCTAssertEqual(attached.count, 2)
        attached.element(boundBy: 0).tap()
        XCTAssertTrue(
            crosses.firstMatch.waitForNonExistence(timeout: wait),
            "a touch on a photo doesn't put the × away"
        )
        attached.element(boundBy: 0).tap()
        XCTAssertTrue(shows("1 of 2"), "a photo touched doesn't open among those attached")
        keep("attached-open")
        app.buttons["remove-picture"].tap()
        XCTAssertTrue(shows("1 of 1"), "the bin doesn't take the photo off")
        app.buttons["remove-picture"].tap()
        XCTAssertTrue(
            app.buttons["close-picture"].waitForNonExistence(timeout: wait),
            "the viewer stays with no photo left"
        )
        XCTAssertTrue(attached.firstMatch.waitForNonExistence(timeout: wait))
        XCTAssertTrue(composer.exists)
    }

    /// A picture held down offers what's done with it, and nothing is until one is chosen: including
    /// has it join the message, once however often it's chosen, and go with it: the message sent
    /// shows it, and the chat's library still has it once.
    func includesAPicture(from composer: XCUIElement) throws {
        let given = app.buttons.matching(identifier: "chat-picture")
        let attached = app.buttons.matching(identifier: "attached-file")
        let drawn = try XCTUnwrap(
            given.allElementsBoundByIndex.first { $0.label == "A ledger, before" }
        )
        for _ in 0..<2 {
            drawn.press(forDuration: 1)
            let include = app.buttons["Include in Message"]
            XCTAssertTrue(
                include.waitForExistence(timeout: wait),
                "a picture held down offers nothing"
            )
            XCTAssertTrue(app.buttons["Copy"].exists && app.buttons["Share"].exists)
            XCTAssertFalse(attached.element(boundBy: 1).exists)
            keep("picture-menu")
            include.tap()
            XCTAssertTrue(include.waitForNonExistence(timeout: wait))
        }
        XCTAssertTrue(
            attached.firstMatch.waitForExistence(timeout: wait),
            "a picture included doesn't join the message"
        )
        XCTAssertFalse(app.buttons["close-picture"].exists, "a picture held down opens")
        XCTAssertEqual(attached.count, 1)
        keep("included")
        composer.tap()
        composer.typeText("Make this one blue")
        app.buttons["Send"].tap()
        XCTAssertTrue(
            app.staticTexts["You said: Make this one blue"].waitForExistence(timeout: wait),
            "the message with it wasn't answered"
        )
        XCTAssertTrue(attached.firstMatch.waitForNonExistence(timeout: wait))
        keep("included-sent")
    }

    /// Attaches the first `count` photos of the phone's library, from iOS's own picker.
    private func attach(_ count: Int) throws {
        app.buttons["composer-plus"].tap()
        let photos = app.buttons["Photos"]
        XCTAssertTrue(photos.waitForExistence(timeout: wait))
        photos.tap()
        let library = app.images.matching(NSPredicate(format: "label BEGINSWITH 'Photo'"))
        XCTAssertTrue(
            library.element(boundBy: count - 1).waitForExistence(timeout: wait),
            "iOS's picker shows no photos: \(app.debugDescription)"
        )
        for at in 0..<count { library.element(boundBy: at).tap() }
        app.buttons["Add"].tap()
    }
}
