import XCTest

/// Joining: the first launch, and the host's code typed in the join screen.
extension JourneyTests {
    /// First launch; then the host's `code`, as the host writes it, typed in the join screen as a
    /// person keys it: the home lists the host's repositories.
    func joins(code: String) throws {
        app.launch()
        let have = app.buttons["I have it"]
        XCTAssertTrue(have.waitForExistence(timeout: wait))
        have.tap()
        let typeCode = app.buttons[Shown.typeCode]
        XCTAssertTrue(typeCode.waitForExistence(timeout: wait))
        typeCode.tap()
        let field = app.textFields[Shown.typedCode]
        XCTAssertTrue(field.waitForExistence(timeout: wait))
        field.tap()
        field.typeText(code.replacingOccurrences(of: " · ", with: " "))
        app.buttons[Shown.joinTypedCode].tap()
        XCTAssertTrue(
            app.buttons[Shown.repoMenu].waitForExistence(timeout: wait),
            "the home doesn't list the host's repository"
        )
    }
}
