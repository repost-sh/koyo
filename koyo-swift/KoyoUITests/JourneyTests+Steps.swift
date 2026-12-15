import XCTest

/// What the journey finds the app's elements by, as the app names them, and what it reads on them
/// in more than one stage.
enum Shown {
    /// The menu of the repository the host's project is, on the home's list.
    static let repoMenu = "repo-menu-koyo"
    static let composer = "composer"
    /// The composer's chips for what a chat is set to.
    static let chatModel = "chat-model"
    static let chatEffort = "chat-effort"
    static let chatPermission = "chat-permission"
    static let notice = "notice"
    static let joinMessage = "join-message"
    /// The join screen's way to type a code, its field and what joins with what's typed.
    static let typeCode = "Type the code"
    static let typedCode = "typed-code"
    static let joinTypedCode = "join-typed-code"
    static let notACode =
        "That isn't a code. Type the address and the eight digits Add Device shows."
    static let confirmRemove = "confirm-remove"
    /// What a chat's and a terminal's row on the home are named by, before its id or handle.
    static let chatPrefix = "chat-"
    static let terminalPrefix = "terminal-"
    static let scan = "Scan the code in Koyo → Settings → Remote access → Add Device."
    static let thisIPhone = "This iPhone"
}

/// The steps every stage of the journey takes.
extension JourneyTests {
    /// The buttons named with `prefix` before what they name, as the home's chats and terminals are.
    func listed(_ prefix: String) -> XCUIElementQuery {
        app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", prefix))
    }

    /// What `element` is named after `prefix`: a chat's id, or a terminal's handle.
    func named(_ element: XCUIElement, after prefix: String) -> String {
        String(element.identifier.dropFirst(prefix.count))
    }

    /// The home, by its Settings button.
    var home: XCUIElement { app.buttons["settings"] }

    /// The button back to the home from a session up close.
    var homeBack: XCUIElement { app.buttons["home-back"] }

    /// The eye, which shows the home as its list or as the overview, selected for the overview.
    var eye: XCUIElement { app.buttons["home-display"] }

    /// Waits until the home shows, its list or its overview, no session up close.
    func expectHome() throws {
        XCTAssertTrue(homeBack.waitForNonExistence(timeout: wait), "a session stays up close")
        XCTAssertTrue(home.waitForExistence(timeout: wait))
    }

    /// Back to the home from a session up close.
    func goHome() {
        XCTAssertTrue(homeBack.waitForExistence(timeout: wait))
        homeBack.tap()
    }

    /// The home's list, the eye let go when it shows the overview.
    func showList() throws {
        try expectHome()
        if eye.isSelected { eye.tap() }
        XCTAssertTrue(app.descendants(matching: .any)["repo-koyo"].waitForExistence(timeout: wait))
    }

    /// The line under a repository on the home that says the host `name` isn't connected, and how
    /// it stands, `standing`.
    func host(_ name: String, _ standing: String) -> XCUIElement {
        app.descendants(matching: .any)
            .matching(NSPredicate(format: "label == %@", "\(name), \(standing)"))
            .firstMatch
    }

    /// A session of `kind`, New Chat or New Terminal, made from the repository's menu in its main
    /// worktree on the host, from the home's list.
    func make(_ kind: String) throws {
        try showList()
        let menu = app.buttons[Shown.repoMenu]
        XCTAssertTrue(menu.waitForExistence(timeout: wait))
        menu.tap()
        app.buttons[kind].firstMatch.tap()
        let main = app.buttons["main"].firstMatch
        XCTAssertTrue(main.waitForExistence(timeout: wait))
        main.tap()
    }

    /// Waits until `element` is enabled, or not.
    func expect(_ element: XCUIElement, enabled: Bool) throws {
        let enabledNow = NSPredicate(format: "isEnabled == %@", NSNumber(value: enabled))
        let waited = XCTWaiter.wait(
            for: [XCTNSPredicateExpectation(predicate: enabledNow, object: element)],
            timeout: wait
        )
        XCTAssertEqual(
            waited,
            .completed,
            "\(element) didn't become \(enabled ? "enabled" : "disabled")"
        )
    }

    /// Waits until `element` says `label`.
    func expect(_ element: XCUIElement, says label: String) throws {
        let saying = NSPredicate(format: "label == %@", label)
        let waited = XCTWaiter.wait(
            for: [XCTNSPredicateExpectation(predicate: saying, object: element)],
            timeout: wait
        )
        XCTAssertEqual(waited, .completed, "\(element) didn't come to say \(label)")
    }

    /// Waits until the terminal shows a line that is `line` alone, the output and not the
    /// command that printed it.
    func expect(_ screen: XCUIElement, shows line: String) throws {
        let shown = NSPredicate { element, _ in
            ((element as? any XCUIElementAttributes)?.value as? String)?
                .split(separator: "\n")
                .contains { $0.trimmingCharacters(in: .whitespaces) == line } == true
        }
        let found = expectation(for: shown, evaluatedWith: screen)
        wait(for: [found], timeout: wait)
    }

    /// Checks the terminal shows no line that is `line` alone, once what was typed after it shows.
    func expect(_ screen: XCUIElement, lacks line: String) throws {
        let shown = (screen.value as? String ?? "").split(separator: "\n")
        XCTAssertFalse(
            shown.contains { $0.trimmingCharacters(in: .whitespaces) == line },
            "\(line) reached the host"
        )
    }

    /// Keeps the screen as it is now in KOYO_SHOTS, named for the appearance the Simulator was
    /// given for this run.
    func shoot(_ name: String) throws {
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
    func ask(_ command: String) throws -> String {
        let line = try given("KOYO_HOST")
        let (host, port) = try XCTUnwrap(
            line.split(separator: ":").map(String.init).pair,
            "KOYO_HOST is \(line)"
        )
        return try ControlLine(host: host, port: try XCTUnwrap(UInt16(port))).ask(command)
    }

    func given(_ name: String) throws -> String {
        try XCTUnwrap(ProcessInfo.processInfo.environment[name], "script/phone test names \(name)")
    }
}

extension Array where Element == String {
    fileprivate var pair: (String, String)? {
        count == 2 ? (self[0], self[1]) : nil
    }
}
