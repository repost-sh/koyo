import XCTest

/// A worktree made and deleted.
extension JourneyTests {
    /// A worktree made from the host's menu, from the branch picked at first, its name previewed
    /// as the branch it makes: a chat opens in it, as the Mac opens one, and the home lists it
    /// under its branch. Then deleted from its header
    /// there, its branch with it as the host offers when nothing goes with it, its chat closed
    /// first: the home lists it no more.
    func worktrees(_ look: String) throws {
        let menu = app.buttons[Shown.hostMenu]
        XCTAssertTrue(menu.waitForExistence(timeout: wait))
        menu.tap()
        app.buttons["New Worktree"].firstMatch.tap()
        app.buttons["koyo"].firstMatch.tap()
        let name = app.textFields["new-worktree-name"]
        XCTAssertTrue(name.waitForExistence(timeout: wait))
        let create = app.buttons["new-worktree-create"]
        XCTAssertTrue(create.waitForExistence(timeout: wait))
        XCTAssertTrue(
            app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'main'")).firstMatch
                .isSelected,
            "the default branch isn't picked"
        )
        name.tap()
        name.typeText("phone \(look)")
        try expect(create, enabled: true)
        let previewed = app.staticTexts["new-worktree-branch"]
        XCTAssertTrue(previewed.waitForExistence(timeout: wait))
        let branch = previewed.label
        XCTAssertTrue(
            branch.hasSuffix("phone-\(look)"),
            "the name isn't previewed as the branch it makes"
        )
        try shoot("11-new-worktree")
        create.tap()
        let composer = app.textFields[Shown.composer]
        XCTAssertTrue(
            composer.waitForExistence(timeout: wait),
            "no chat opened in the worktree made"
        )
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(home.waitForExistence(timeout: wait))
        let header = app.descendants(matching: .any).matching(
            NSPredicate(format: "label == %@", branch)
        ).firstMatch
        XCTAssertTrue(header.waitForExistence(timeout: wait), "the worktree made isn't listed")
        let chat = listed(Shown.chatPrefix)
            .firstMatch
        XCTAssertTrue(chat.waitForExistence(timeout: wait))

        header.press(forDuration: 1)
        app.buttons["Delete Worktree"].firstMatch.tap()
        let confirm = app.buttons["delete-worktree-confirm"]
        XCTAssertTrue(confirm.waitForExistence(timeout: wait))
        try expect(confirm, enabled: true)
        XCTAssertTrue(
            app.staticTexts["Nothing uncommitted is lost."].exists,
            "Delete doesn't say what goes"
        )
        XCTAssertEqual(
            app.switches["delete-worktree-branch"].value as? String,
            "1",
            "the branch isn't offered to go along"
        )
        XCTAssertTrue(
            app.staticTexts["Every commit on it is on another branch too."].exists,
            "Delete branch has no note"
        )
        try shoot("12-delete-worktree")
        confirm.tap()
        XCTAssertTrue(confirm.waitForNonExistence(timeout: wait))
        XCTAssertTrue(
            header.waitForNonExistence(timeout: wait),
            "the worktree deleted is still listed"
        )
    }
}
