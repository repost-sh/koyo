import XCTest

/// Joining: the first launch, the join screen, a code typed in it, and a device joining.
extension JourneyTests {
    /// First launch; then typed in the join screen, a code that reaches nothing, what isn't a
    /// code, one the host refuses, each saying why it didn't join, and the host's own.
    func joins(code: String, refused: String) throws {
        app.launch()
        let tailscale = app.staticTexts[
            "Koyo reaches your computers through Tailscale. Install it and sign in with the same account."
        ]
        XCTAssertTrue(tailscale.waitForExistence(timeout: wait))
        XCTAssertTrue(app.buttons["Get Tailscale"].exists)
        try shoot("01-first-launch")
        app.buttons["I have it"].tap()
        try expectJoinScreenAlone("02-join")

        let unreached = "127.0.0.1:1 0000 0000"
        openTyping()
        enter(unreached)
        try shoot("02-join-typing")
        app.buttons[Shown.joinTypedCode].tap()
        try expectJoinMessage("Can't reach 127.0.0.1:1. Check that Tailscale is connected.")
        try shoot("02-join-cant-reach")

        let short = "127.0.0.1:1 0000 000"
        enter(short, over: unreached)
        app.buttons[Shown.joinTypedCode].tap()
        try expectJoinMessage(Shown.notACode)
        try shoot("03-join-not-a-code")

        enter(keyed(refused), over: short)
        app.buttons[Shown.joinTypedCode].tap()
        try expectJoinMessage("That code didn't work.")
        try shoot("03-join-code-refused")

        enter(keyed(code), over: keyed(refused))
        app.buttons[Shown.joinTypedCode].tap()
        try expectHome()
        XCTAssertTrue(
            app.descendants(matching: .any)["repo-koyo"].waitForExistence(timeout: wait),
            "the home doesn't list the host's repository"
        )
        XCTAssertTrue(app.descendants(matching: .any)["repo-site"].exists)
        XCTAssertFalse(eye.isSelected, "the home doesn't start as its list")
        XCTAssertTrue(app.staticTexts["No sessions"].waitForExistence(timeout: wait))
        XCTAssertFalse(app.staticTexts[Shown.notice].exists, "joining said a device joined")
        try shoot("04-home")
    }

    /// Another device joins while the app is open: said once, then gone.
    func another(joining name: String) throws {
        XCTAssertEqual(try ask("join \(name)"), "joined")
        let notice = app.staticTexts[Shown.notice]
        XCTAssertTrue(notice.waitForExistence(timeout: wait))
        XCTAssertEqual(notice.label, "\(name) joined your devices.")
        try shoot("05-device-joined")
        XCTAssertTrue(notice.waitForNonExistence(timeout: wait))
    }

    /// The join screen, kept as `shot`, saying what to scan and nothing under it.
    func expectJoinScreenAlone(_ shot: String) throws {
        let scan = app.staticTexts[Shown.scan]
        XCTAssertTrue(scan.waitForExistence(timeout: wait))
        XCTAssertTrue(app.buttons[Shown.typeCode].exists, "the join screen has no Type the code")
        try shoot(shot)
        let message = app.staticTexts[Shown.joinMessage]
        XCTAssertFalse(
            message.exists,
            "the join screen says \(message.exists ? message.label : "")"
        )
    }

    func expectJoinMessage(_ said: String) throws {
        let message = app.staticTexts[Shown.joinMessage]
        XCTAssertTrue(message.waitForExistence(timeout: wait))
        XCTAssertEqual(message.label, said)
    }

    /// Joins with `code`, as the host writes it, typed in the join screen as a person keys it.
    func joinTyping(_ code: String) {
        openTyping()
        enter(keyed(code))
        app.buttons[Shown.joinTypedCode].tap()
    }

    /// Presses Type the code on the join screen, which opens its field.
    func openTyping() {
        let typeCode = app.buttons[Shown.typeCode]
        XCTAssertTrue(typeCode.waitForExistence(timeout: wait))
        typeCode.tap()
        XCTAssertTrue(app.textFields[Shown.typedCode].waitForExistence(timeout: wait))
    }

    /// Types `text` in the join screen's field, after deleting `held`, what it holds, from its
    /// end, where a tap past what it holds puts the cursor.
    func enter(_ text: String, over held: String = "") {
        let field = app.textFields[Shown.typedCode]
        field.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.5)).tap()
        field.typeText(
            String(repeating: XCUIKeyboardKey.delete.rawValue, count: held.count) + text
        )
    }

    /// What a person keys of `code`, as the host writes it, on the phone's keyboard, which has no
    /// dot between the address and the digits: the address, a space, then the digits.
    func keyed(_ code: String) -> String {
        code.replacingOccurrences(of: " · ", with: " ")
    }
}
