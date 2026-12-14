import XCTest

/// Joining: the first launch, the join screen, and a device joining.
extension JourneyTests {
    /// First launch, a code that reaches nothing, one the host refuses, and the host's own.
    func joins(code: String, refused: String) throws {
        launch(scanning: "KOYO:127.0.0.1:1/00000000")
        let tailscale = app.staticTexts[
            "Koyo reaches your computers through Tailscale. Install it and sign in with the same account."
        ]
        XCTAssertTrue(tailscale.waitForExistence(timeout: wait))
        XCTAssertTrue(app.buttons["Get Tailscale"].exists)
        try shoot("01-first-launch")
        app.buttons["I have it"].tap()
        let scan = app.staticTexts[Shown.scan]
        XCTAssertTrue(scan.waitForExistence(timeout: wait))
        try expectJoinMessage("Can't reach 127.0.0.1:1. Check that Tailscale is connected.")
        try shoot("02-join-cant-reach")

        launch(scanning: refused)
        try expectJoinMessage("That code didn't work.")
        try shoot("03-join-code-refused")

        launch(scanning: code)
        XCTAssertTrue(home.waitForExistence(timeout: wait))
        XCTAssertTrue(
            host("koyo-macbook").waitForExistence(timeout: wait),
            "the home doesn't list the host"
        )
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

    func launch(scanning code: String) {
        app.terminate()
        app = XCUIApplication()
        app.launchArguments = ["-scanned-code", code]
        app.launch()
    }
}
