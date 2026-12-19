import XCTest

/// A worktree made and deleted.
extension JourneyTests {
    /// A worktree made from the host's menu, from the branch picked at first, its name previewed
    /// as the branch it makes: a chat opens in it, and the home lists it under its branch. Then
    /// deleted from its header, its chat closed first: the home lists it no more.
    func makesAWorktree() throws {
        try openMenu()
        app.buttons["New Worktree"].firstMatch.tap()
        let name = app.textFields["new-worktree-name"]
        XCTAssertTrue(name.waitForExistence(timeout: wait))
        let create = app.buttons["new-worktree-create"]
        name.tap()
        name.typeText("phone journey")
        try expect(create, enabled: true)
        let previewed = app.staticTexts["new-worktree-branch"]
        XCTAssertTrue(previewed.waitForExistence(timeout: wait))
        let branch = previewed.label
        XCTAssertTrue(
            branch.hasSuffix("phone-journey"),
            "the name isn't previewed as the branch it makes"
        )
        create.tap()
        XCTAssertTrue(
            app.textFields[Shown.composer].waitForExistence(timeout: wait),
            "no chat opened in the worktree made"
        )
        homeBack.tap()
        waitForList()
        let header = app.descendants(matching: .any).matching(
            NSPredicate(format: "label == %@", branch)
        ).firstMatch
        XCTAssertTrue(header.waitForExistence(timeout: wait), "the worktree made isn't listed")
        header.press(forDuration: 1)
        app.buttons["Delete Worktree"].firstMatch.tap()
        let confirm = app.buttons["delete-worktree-confirm"]
        try expect(confirm, enabled: true)
        confirm.tap()
        XCTAssertTrue(
            header.waitForNonExistence(timeout: wait),
            "the worktree deleted is still listed"
        )
    }
}
