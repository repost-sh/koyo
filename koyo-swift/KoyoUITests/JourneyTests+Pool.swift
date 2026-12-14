import UIKit
import XCTest

/// The pool: its host lost and found, Your devices, the host set up again, and this phone leaving.
extension JourneyTests {
    /// The host's gateway stopped while the home shows: the host's header says it's reconnected
    /// to, then offline once a call fails, the host still listed with its menu, and the host back
    /// once the gateway is.
    func reconnects() throws {
        XCTAssertTrue(host("koyo-macbook").waitForExistence(timeout: wait))
        XCTAssertEqual(try ask("stop"), "stopping")
        XCTAssertTrue(host("koyo-macbook", "Reconnecting").waitForExistence(timeout: wait))
        try shoot("11-host-reconnecting")
        XCTAssertTrue(host("koyo-macbook", "Offline").waitForExistence(timeout: wait))
        XCTAssertTrue(
            app.buttons[Shown.hostMenu].exists,
            "a host that can't be reached left the home"
        )
        try shoot("12-host-offline")
        XCTAssertEqual(try ask("start"), "started")
        XCTAssertTrue(host("koyo-macbook").waitForExistence(timeout: reconnect))
        XCTAssertFalse(app.staticTexts[Shown.notice].exists, "a device was said to join again")
    }

    /// Your devices, this phone, the host and the device that joined. This phone removed by the
    /// host while the app is open, then joined again with a code typed and removed from its own
    /// list: each time the join screen comes back saying nothing but what to scan.
    func devices() throws {
        openDevices()
        let phone = app.cells.containing(.staticText, identifier: Shown.thisIPhone).firstMatch
        XCTAssertTrue(phone.waitForExistence(timeout: wait))
        XCTAssertTrue(
            app.cells.containing(.staticText, identifier: "koyo-macbook").firstMatch.exists
        )
        XCTAssertTrue(app.staticTexts["Connected"].exists)
        try shoot("13-devices")

        XCTAssertEqual(try ask("remove \(UIDevice.current.name)"), "removed")
        try expectJoinScreenAlone("14-removed-by-host")

        joinTyping(try ask("code"))
        XCTAssertTrue(home.waitForExistence(timeout: wait))
        openDevices()
        XCTAssertTrue(phone.waitForExistence(timeout: wait))
        phone.swipeLeft()
        app.buttons["Remove"].firstMatch.tap()
        let confirm = app.buttons[Shown.confirmRemove].firstMatch
        XCTAssertTrue(confirm.waitForExistence(timeout: wait))
        try shoot("15-remove-this-phone")
        confirm.tap()
        try expectJoinScreenAlone("16-join-after-removal")
    }

    /// The host set up again, a new key at its address: its header says so, not that it's
    /// offline; and Join in Your devices takes its new code, typed, after which the host's new
    /// pool is listed and nothing of the one before, the device that joined it included, and
    /// nothing is said to have joined: this phone joined the pool, not the pool this phone.
    func setUpAgain(_ look: String) throws {
        joinTyping(try ask("code"))
        XCTAssertTrue(home.waitForExistence(timeout: wait))
        XCTAssertTrue(host("koyo-macbook").waitForExistence(timeout: wait))
        XCTAssertEqual(try ask("replace"), "replaced")
        XCTAssertTrue(host("koyo-macbook", "Set up again").waitForExistence(timeout: reconnect))
        try shoot("17-host-set-up-again")

        openDevices()
        let before = app.staticTexts["iPad \(look)"]
        XCTAssertTrue(before.waitForExistence(timeout: wait))
        XCTAssertTrue(app.staticTexts["Set up again"].waitForExistence(timeout: reconnect))
        app.buttons["join"].tap()
        openTyping()
        enter(keyed(try ask("code")))
        try shoot("18-join-typing")
        app.buttons[Shown.joinTypedCode].tap()
        XCTAssertTrue(app.staticTexts["Connected"].waitForExistence(timeout: wait))
        let notice = app.staticTexts[Shown.notice]
        XCTAssertFalse(notice.exists, "joining a pool said \(notice.exists ? notice.label : "")")
        XCTAssertTrue(
            before.waitForNonExistence(timeout: wait),
            "a device of the pool before is still listed"
        )
        XCTAssertFalse(
            app.staticTexts["Set up again"].exists,
            "the host as it was before is still listed"
        )
        XCTAssertEqual(app.cells.containing(.staticText, identifier: "koyo-macbook").count, 1)
        XCTAssertTrue(
            app.cells.containing(.staticText, identifier: Shown.thisIPhone).firstMatch.exists
        )
        try shoot("18-joined-again")
    }

    /// This iPhone removed with its host stopped: the question says the host keeps listing it,
    /// the join screen comes back, and the host, started again, lists it until it removes it.
    func leaves() throws {
        XCTAssertEqual(try ask("stop"), "stopping")
        XCTAssertTrue(app.staticTexts["Offline"].waitForExistence(timeout: wait))
        app.cells.containing(.staticText, identifier: Shown.thisIPhone).firstMatch.swipeLeft()
        app.buttons["Remove"].firstMatch.tap()
        let confirm = app.buttons[Shown.confirmRemove].firstMatch
        XCTAssertTrue(confirm.waitForExistence(timeout: wait))
        XCTAssertTrue(
            app.staticTexts[
                "Your computers can't be told, so they'll list this iPhone until you remove it there."
            ].exists
        )
        try shoot("19-remove-this-phone-untold")
        confirm.tap()
        try expectJoinScreenAlone("20-left-untold")
        XCTAssertEqual(try ask("start"), "started")
        XCTAssertEqual(
            try ask("remove \(UIDevice.current.name)"),
            "removed",
            "the host doesn't list the phone that left untold"
        )
    }

    /// Your devices, from Settings.
    func openDevices() {
        XCTAssertTrue(home.waitForExistence(timeout: wait))
        home.tap()
        let devices = app.buttons["devices"]
        XCTAssertTrue(devices.waitForExistence(timeout: wait))
        devices.tap()
    }
}
