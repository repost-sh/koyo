import XCTest

/// What the journey finds the app's elements by, as the app names them.
enum Shown {
    /// The menu of the repository the host's project is, on the home's list.
    static let repoMenu = "repo-menu-koyo"
    static let composer = "composer"
    /// The join screen's way to type a code, its field and what joins with what's typed.
    static let typeCode = "Type the code"
    static let typedCode = "typed-code"
    static let joinTypedCode = "join-typed-code"
}

/// The steps every stage of the journey takes.
extension JourneyTests {
    /// The button back to the home from a session up close (custom in Overview, system back button
    /// on the List navigation stack).
    var homeBack: XCUIElement {
        let custom = app.buttons["home-back"]
        return custom.exists ? custom : app.navigationBars.buttons.element(boundBy: 0)
    }

    /// The home's list, the eye let go when it shows the overview.
    func showList() {
        let eye = app.buttons["home-display"]
        XCTAssertTrue(eye.waitForExistence(timeout: wait), "the home doesn't show")
        if eye.isSelected { eye.tap() }
    }

    /// The repository's menu on the home's list, opened.
    func openMenu() throws {
        showList()
        let menu = app.buttons[Shown.repoMenu]
        XCTAssertTrue(menu.waitForExistence(timeout: wait))
        menu.tap()
    }

    /// A session of `kind`, New Chat or New Terminal, made from the repository's menu in its main
    /// worktree on the host, from the home's list.
    func make(_ kind: String) throws {
        try openMenu()
        app.buttons[kind].firstMatch.tap()
        app.buttons["main"].firstMatch.tap()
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

    /// The host's answer to `command` on its control line.
    func ask(_ command: String) throws -> String {
        let line = try XCTUnwrap(
            ProcessInfo.processInfo.environment["KOYO_HOST"],
            "script/phone test names KOYO_HOST"
        )
        let (host, port) = try XCTUnwrap(
            line.split(separator: ":").map(String.init).pair,
            "KOYO_HOST is \(line)"
        )
        return try ControlLine(host: host, port: try XCTUnwrap(UInt16(port))).ask(command)
    }
}

extension Array where Element == String {
    fileprivate var pair: (String, String)? {
        count == 2 ? (self[0], self[1]) : nil
    }
}
