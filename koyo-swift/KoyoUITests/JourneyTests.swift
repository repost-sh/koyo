import UIKit
import XCTest

/// The phone as a person uses it, against a real host `script/phone test` runs on this Mac's
/// loopback (`phone_host serve`), whose control line it names as KOYO_HOST: first launch, a code
/// that reaches nothing and one the host refuses, joining with a code of the host's, another
/// device joining and said once, the project's list following chats and terminals made and
/// closed elsewhere, chats made, answered, kept and closed here and elsewhere,
/// terminals made, typed into across a lost connection and the app put away, and closed here and
/// elsewhere, the host's gateway stopped and started again, its worktree's row saying so, Your
/// devices, and this phone removed by the host and by itself, each bringing back the join screen;
/// then the host set up again under a new key, said so on its worktree's row, and joined again
/// from Your devices, its new pool alone listed and none of its devices said to join; and this
/// phone removed with its host stopped, which still brings back the join screen while the host
/// keeps listing it.
/// Each screen is kept in KOYO_SHOTS; the script runs this once light and once dark, KOYO_LOOK.
@MainActor
final class JourneyTests: XCTestCase {
    private var app = XCUIApplication()
    /// How long a step waits for what it waits on: a host on loopback answers in well under it.
    private let wait: TimeInterval = 30
    /// How long the host may take to be reached again once its gateway is back: a phone calls a
    /// host it couldn't reach after twice as long each time, up to twelve heartbeats of five
    /// seconds.
    private let reconnect: TimeInterval = 75

    override func setUp() async throws {
        continueAfterFailure = false
    }

    func testAPhoneJoinsWorksAHostAndIsRemovedFromThePool() throws {
        let look = try given("KOYO_LOOK")
        let code = try ask("code")
        let refused = String(code.dropLast(8)) + (code.hasSuffix("00000000") ? "11111111" : "00000000")
        try joins(code: code, refused: refused)
        try another(joining: "iPad \(look)")

        app.buttons["koyo"].tap()
        try follows()
        try chats(look)
        try terminals(look)
        app.navigationBars.buttons.firstMatch.tap()

        try reconnects()
        try devices()
        try setUpAgain(look)
        try leaves()
    }

    /// First launch, a code that reaches nothing, one the host refuses, and the host's own.
    private func joins(code: String, refused: String) throws {
        launch(scanning: "KOYO:127.0.0.1:1/00000000")
        let tailscale = app.staticTexts["Koyo reaches your computers through Tailscale. Install it and sign in with the same account."]
        XCTAssertTrue(tailscale.waitForExistence(timeout: wait))
        XCTAssertTrue(app.buttons["Get Tailscale"].exists)
        try shoot("01-first-launch")
        app.buttons["I have it"].tap()
        let scan = app.staticTexts["Scan the code in Koyo → Settings → Remote access → Add Device."]
        XCTAssertTrue(scan.waitForExistence(timeout: wait))
        try expectJoinMessage("Can't reach 127.0.0.1:1. Check that Tailscale is connected.")
        try shoot("02-join-cant-reach")

        launch(scanning: refused)
        try expectJoinMessage("That code didn't work.")
        try shoot("03-join-code-refused")

        launch(scanning: code)
        XCTAssertTrue(app.buttons["koyo"].waitForExistence(timeout: wait))
        XCTAssertFalse(app.staticTexts["notice"].exists, "joining said a device joined")
        try shoot("04-projects")
    }

    /// Another device joins while the app is open: said once, then gone.
    private func another(joining name: String) throws {
        XCTAssertEqual(try ask("join \(name)"), "joined")
        let notice = app.staticTexts["notice"]
        XCTAssertTrue(notice.waitForExistence(timeout: wait))
        XCTAssertEqual(notice.label, "\(name) joined your devices.")
        try shoot("05-device-joined")
        XCTAssertTrue(notice.waitForNonExistence(timeout: wait))
    }

    /// The project's list follows its host while it shows, its worktree's row naming the host: a
    /// chat and a terminal another device makes there appear in it, and leave it as that device
    /// closes them.
    private func follows() throws {
        XCTAssertTrue(row("koyo-macbook").waitForExistence(timeout: wait), "the worktree's row doesn't name its host")
        XCTAssertTrue(app.buttons["New Chat"].waitForExistence(timeout: wait))
        let thread = try ask("make-chat")
        let chat = app.buttons["chat-\(thread)"]
        XCTAssertTrue(chat.waitForExistence(timeout: wait), "a chat made elsewhere isn't listed")
        let handle = try ask("open-terminal")
        let terminal = app.buttons["terminal-\(handle)"]
        XCTAssertTrue(terminal.waitForExistence(timeout: wait), "a terminal opened elsewhere isn't listed")
        try shoot("06-project")
        XCTAssertEqual(try ask("close-chat \(thread)"), "closed")
        XCTAssertEqual(try ask("close-terminal \(handle)"), "closed")
        XCTAssertTrue(chat.waitForNonExistence(timeout: wait), "a chat closed elsewhere is still listed")
        XCTAssertTrue(terminal.waitForNonExistence(timeout: wait), "a terminal closed elsewhere is still listed")
    }

    /// A chat made, ready to type, said something to, answered, and closed from here. Another
    /// made and written in without sending, left, opened again with what was written kept, and
    /// closed on another device: its screen leaves by itself.
    private func chats(_ look: String) throws {
        let make = app.buttons["New Chat"]
        XCTAssertTrue(make.waitForExistence(timeout: wait))
        XCTAssertTrue(app.buttons["New Terminal"].exists)
        make.tap()
        let composer = app.textFields["composer"]
        XCTAssertTrue(composer.waitForExistence(timeout: wait))
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: wait), "a new chat isn't ready to type")
        let said = "Is it on, \(look)?"
        composer.typeText(said)
        app.buttons["Send"].tap()
        XCTAssertTrue(app.staticTexts["You said: \(said)"].waitForExistence(timeout: wait))
        XCTAssertTrue(app.staticTexts[said].exists)
        try shoot("07-chat")
        app.buttons["close-chat"].tap()
        XCTAssertTrue(make.waitForExistence(timeout: wait))
        let first = app.buttons.matching(NSPredicate(format: "label == %@", said)).firstMatch
        XCTAssertFalse(first.exists, "the chat closed here is still listed")

        make.tap()
        XCTAssertTrue(composer.waitForExistence(timeout: wait))
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: wait))
        let written = "kept \(look)"
        composer.typeText(written)
        app.navigationBars.buttons.firstMatch.tap()
        let listed = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'chat-'")).firstMatch
        XCTAssertTrue(listed.waitForExistence(timeout: wait))
        let thread = String(listed.identifier.dropFirst("chat-".count))
        listed.tap()
        XCTAssertTrue(composer.waitForExistence(timeout: wait))
        XCTAssertEqual(composer.value as? String, written, "what was written didn't stay")
        XCTAssertEqual(try ask("close-chat \(thread)"), "closed")
        XCTAssertTrue(composer.waitForNonExistence(timeout: wait), "the chat closed elsewhere stays on screen")
        XCTAssertTrue(make.waitForExistence(timeout: wait))
        XCTAssertTrue(listed.waitForNonExistence(timeout: wait), "the chat closed elsewhere is still listed")
    }

    /// A terminal made and attached, `echo` typed and its output on the screen; its host's
    /// gateway stopped, the screen saying so and what's typed meanwhile going nowhere, then back;
    /// again once the app was put away and brought back; then closed here once the Mac's question
    /// is answered. Another made, then closed on another device: its screen leaves by itself.
    /// Each line is this run's own, the output told from the command by the sum the shell works
    /// out.
    private func terminals(_ look: String) throws {
        let listed = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'terminal-'"))
        let before = listed.count
        app.buttons["New Terminal"].tap()
        let screen = app.textViews["terminal"]
        XCTAssertTrue(screen.waitForExistence(timeout: wait))
        screen.typeText("echo koyo-$((40+2))-\(look)\n")
        try expect(screen, shows: "koyo-42-\(look)")
        try shoot("08-terminal")

        let link = app.staticTexts["terminal-link"]
        XCTAssertEqual(try ask("stop"), "stopping")
        XCTAssertTrue(link.waitForExistence(timeout: wait))
        try shoot("09-terminal-reconnecting")
        screen.typeText("echo lost-$((40+2))-\(look)\n")
        XCTAssertEqual(try ask("start"), "started")
        XCTAssertTrue(link.waitForNonExistence(timeout: reconnect))
        screen.typeText("echo found-$((40+2))-\(look)\n")
        try expect(screen, shows: "found-42-\(look)")
        try expect(screen, lacks: "lost-42-\(look)")

        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(screen.waitForExistence(timeout: wait))
        if link.exists { XCTAssertTrue(link.waitForNonExistence(timeout: reconnect)) }
        screen.typeText("echo back-$((6*7))-\(look)\n")
        try expect(screen, shows: "back-42-\(look)")
        screen.typeText("sleep 600\n")
        app.navigationBars.buttons.firstMatch.tap()
        let made = listed.element(boundBy: before)
        XCTAssertTrue(made.waitForExistence(timeout: wait))
        made.tap()
        XCTAssertTrue(screen.waitForExistence(timeout: wait))
        try expect(screen, shows: "back-42-\(look)")
        app.buttons["close-terminal"].tap()
        let confirm = app.buttons["confirm-close"].firstMatch
        XCTAssertTrue(confirm.waitForExistence(timeout: wait))
        try shoot("10-close-busy-terminal")
        confirm.tap()
        XCTAssertTrue(app.buttons["New Terminal"].waitForExistence(timeout: wait))
        XCTAssertTrue(made.waitForNonExistence(timeout: wait), "the terminal closed is still listed")

        app.buttons["New Terminal"].tap()
        XCTAssertTrue(screen.waitForExistence(timeout: wait))
        app.navigationBars.buttons.firstMatch.tap()
        let other = listed.element(boundBy: before)
        XCTAssertTrue(other.waitForExistence(timeout: wait))
        let handle = String(other.identifier.dropFirst("terminal-".count))
        other.tap()
        XCTAssertTrue(screen.waitForExistence(timeout: wait))
        XCTAssertEqual(try ask("close-terminal \(handle)"), "closed")
        XCTAssertTrue(screen.waitForNonExistence(timeout: wait), "the terminal closed elsewhere stays on screen")
        XCTAssertTrue(app.buttons["New Terminal"].waitForExistence(timeout: wait))
        XCTAssertTrue(other.waitForNonExistence(timeout: wait), "the terminal closed elsewhere is still listed")
    }

    /// The host's gateway stopped while its project shows: the worktree's row says the host is
    /// reconnected to, then offline once a call fails, the worktree still listed with what's in
    /// it, and the host back once the gateway is.
    private func reconnects() throws {
        app.buttons["koyo"].tap()
        XCTAssertTrue(row("koyo-macbook").waitForExistence(timeout: wait))
        XCTAssertEqual(try ask("stop"), "stopping")
        XCTAssertTrue(row("koyo-macbook · Reconnecting…").waitForExistence(timeout: wait))
        try shoot("11-host-reconnecting")
        XCTAssertTrue(row("koyo-macbook · Offline").waitForExistence(timeout: wait))
        XCTAssertTrue(app.buttons["New Terminal"].exists, "the worktree of a host that can't be reached left the list")
        try shoot("12-host-offline")
        XCTAssertEqual(try ask("start"), "started")
        XCTAssertTrue(row("koyo-macbook").waitForExistence(timeout: reconnect))
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(app.buttons["koyo"].waitForExistence(timeout: wait))
        XCTAssertFalse(app.staticTexts["notice"].exists, "a device was said to join again")
    }

    /// Your devices, this phone, the host and the device that joined. This phone removed by the
    /// host while the app is open, then joined again and removed from its own list: each time
    /// the join screen comes back saying nothing but what to scan.
    private func devices() throws {
        app.buttons["devices"].tap()
        let phone = app.cells.containing(.staticText, identifier: "This iPhone").firstMatch
        XCTAssertTrue(phone.waitForExistence(timeout: wait))
        XCTAssertTrue(app.cells.containing(.staticText, identifier: "koyo-macbook").firstMatch.exists)
        XCTAssertTrue(app.staticTexts["Connected"].exists)
        try shoot("13-devices")

        XCTAssertEqual(try ask("remove \(UIDevice.current.name)"), "removed")
        try expectJoinScreenAlone("14-removed-by-host")

        launch(scanning: try ask("code"))
        XCTAssertTrue(app.buttons["koyo"].waitForExistence(timeout: wait))
        app.buttons["devices"].tap()
        XCTAssertTrue(phone.waitForExistence(timeout: wait))
        phone.swipeLeft()
        app.buttons["Remove"].firstMatch.tap()
        let confirm = app.buttons["confirm-remove"].firstMatch
        XCTAssertTrue(confirm.waitForExistence(timeout: wait))
        try shoot("15-remove-this-phone")
        confirm.tap()
        try expectJoinScreenAlone("16-join-after-removal")
    }

    /// The host set up again, a new key at its address: its worktree's row says so, not that
    /// it's offline; and Join… in Your devices takes its new code, after which the host's new pool
    /// is listed and nothing of the one before, the device that joined it included, and nothing
    /// is said to have joined: this phone joined the pool, not the pool this phone.
    private func setUpAgain(_ look: String) throws {
        launch(scanning: try ask("code"))
        XCTAssertTrue(app.buttons["koyo"].waitForExistence(timeout: wait))
        app.buttons["koyo"].tap()
        XCTAssertTrue(row("koyo-macbook").waitForExistence(timeout: wait))
        XCTAssertEqual(try ask("replace"), "replaced")
        XCTAssertTrue(row("koyo-macbook · Set up again").waitForExistence(timeout: reconnect))
        try shoot("17-host-set-up-again")

        launch(scanning: try ask("code"))
        XCTAssertTrue(app.buttons["devices"].waitForExistence(timeout: wait))
        app.buttons["devices"].tap()
        let before = app.staticTexts["iPad \(look)"]
        XCTAssertTrue(before.waitForExistence(timeout: wait))
        XCTAssertTrue(app.staticTexts["Set up again"].waitForExistence(timeout: reconnect))
        app.buttons["join"].tap()
        XCTAssertTrue(app.staticTexts["Connected"].waitForExistence(timeout: wait))
        let notice = app.staticTexts["notice"]
        XCTAssertFalse(notice.exists, "joining a pool said \(notice.exists ? notice.label : "")")
        XCTAssertTrue(before.waitForNonExistence(timeout: wait), "a device of the pool before is still listed")
        XCTAssertFalse(app.staticTexts["Set up again"].exists, "the host as it was before is still listed")
        XCTAssertEqual(app.cells.containing(.staticText, identifier: "koyo-macbook").count, 1)
        XCTAssertTrue(app.cells.containing(.staticText, identifier: "This iPhone").firstMatch.exists)
        try shoot("18-joined-again")
    }

    /// This iPhone removed with its host stopped: the question says the host keeps listing it,
    /// the join screen comes back, and the host, started again, lists it until it removes it.
    private func leaves() throws {
        XCTAssertEqual(try ask("stop"), "stopping")
        XCTAssertTrue(app.staticTexts["Offline"].waitForExistence(timeout: wait))
        app.cells.containing(.staticText, identifier: "This iPhone").firstMatch.swipeLeft()
        app.buttons["Remove"].firstMatch.tap()
        let confirm = app.buttons["confirm-remove"].firstMatch
        XCTAssertTrue(confirm.waitForExistence(timeout: wait))
        XCTAssertTrue(app.staticTexts["Your computers can't be told, so they'll list this iPhone until you remove it there."].exists)
        try shoot("19-remove-this-phone-untold")
        confirm.tap()
        try expectJoinScreenAlone("20-left-untold")
        XCTAssertEqual(try ask("start"), "started")
        XCTAssertEqual(try ask("remove \(UIDevice.current.name)"), "removed", "the host doesn't list the phone that left untold")
    }

    /// The join screen, kept as `shot`, saying what to scan and nothing under it.
    private func expectJoinScreenAlone(_ shot: String) throws {
        let scan = app.staticTexts["Scan the code in Koyo → Settings → Remote access → Add Device."]
        XCTAssertTrue(scan.waitForExistence(timeout: wait))
        try shoot(shot)
        let message = app.staticTexts["join-message"]
        XCTAssertFalse(message.exists, "the join screen says \(message.exists ? message.label : "")")
    }

    /// The row of the project's main worktree, saying `host` after its branch.
    private func row(_ host: String) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label == %@", "main, \(host)")).firstMatch
    }

    private func launch(scanning code: String) {
        app.terminate()
        app = XCUIApplication()
        app.launchArguments = ["-scanned-code", code]
        app.launch()
    }

    private func expectJoinMessage(_ said: String) throws {
        let message = app.staticTexts["join-message"]
        XCTAssertTrue(message.waitForExistence(timeout: wait))
        XCTAssertEqual(message.label, said)
    }

    /// Waits until the terminal shows a line that is `line` alone, the output and not the
    /// command that printed it.
    private func expect(_ screen: XCUIElement, shows line: String) throws {
        let shown = NSPredicate { element, _ in
            ((element as? XCUIElementAttributes)?.value as? String)?
                .split(separator: "\n")
                .contains { $0.trimmingCharacters(in: .whitespaces) == line } == true
        }
        let found = expectation(for: shown, evaluatedWith: screen)
        wait(for: [found], timeout: wait)
    }

    /// Checks the terminal shows no line that is `line` alone, once what was typed after it shows.
    private func expect(_ screen: XCUIElement, lacks line: String) throws {
        let shown = (screen.value as? String ?? "").split(separator: "\n")
        XCTAssertFalse(shown.contains { $0.trimmingCharacters(in: .whitespaces) == line }, "\(line) reached the host")
    }

    /// Keeps the screen as it is now in KOYO_SHOTS, named for the appearance the Simulator was
    /// given for this run.
    private func shoot(_ name: String) throws {
        let folder = URL(filePath: try given("KOYO_SHOTS"), directoryHint: .isDirectory)
        let look = try given("KOYO_LOOK")
        let shot = XCUIScreen.main.screenshot()
        try shot.pngRepresentation.write(to: folder.appending(path: "\(name)-\(look).png"))
        let attachment = XCTAttachment(screenshot: shot)
        attachment.name = "\(name)-\(look)"
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    /// The host's answer to `command` on its control line.
    private func ask(_ command: String) throws -> String {
        let line = try given("KOYO_HOST")
        let (host, port) = try XCTUnwrap(line.split(separator: ":").map(String.init).pair, "KOYO_HOST is \(line)")
        return try ControlLine(host: host, port: try XCTUnwrap(UInt16(port))).ask(command)
    }

    private func given(_ name: String) throws -> String {
        try XCTUnwrap(ProcessInfo.processInfo.environment[name], "script/phone test names \(name)")
    }
}

private extension Array where Element == String {
    var pair: (String, String)? {
        count == 2 ? (self[0], self[1]) : nil
    }
}
