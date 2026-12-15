import XCTest

/// A chat read as its agent answers it, as on the Mac.
extension JourneyTests {
    /// A chat asked for the fake agent's markdown: the message sent in sight and its thinking
    /// seen under the glow, then its work and its answer, the answer's end in sight without a
    /// scroll and its headings, list, code and table set as GitHub sets them; the keyboard let go
    /// with a touch on the chat; scrolled back, the button that takes it to its end shown and
    /// staying, scrolled to its end by hand gone, and back again; the thought opened on a touch,
    /// and the button touched, the end in sight again and the button gone;
    /// the chat made Quiet in Settings, its turn's work folding into one line and what a command
    /// printed going; then pinched into the overview, its card ringed among the others, and
    /// opened again, its page over the whole screen with its composer; and closed, the home
    /// showing.
    func readsAChat(_ look: String) throws {
        try make("New Chat")
        let composer = app.textFields[Shown.composer]
        XCTAssertTrue(composer.waitForExistence(timeout: wait))
        composer.typeText(Shown.showMarkdown)
        app.buttons["Send"].tap()
        let live = app.descendants(matching: .any).matching(identifier: "chat-live").firstMatch
        XCTAssertTrue(live.waitForExistence(timeout: wait), "the chat isn't seen thinking")
        let timeline = app.scrollViews["chat-timeline"]
        try expect(inSight: said(Shown.showMarkdown, in: timeline), "the message sent")
        try shoot("07-chat-read-thinking")

        let answered = said("Keeping the last line")
        XCTAssertTrue(answered.waitForExistence(timeout: wait), "the answer's heading isn't shown")
        let end = said("The test run", in: timeline)
        try expect(inSight: end, "the answer's end")
        let toEnd = app.buttons["scroll-to-end"]
        XCTAssertFalse(toEnd.exists, "the chat at its end offers to go to it")
        timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.02, dy: 0.5)).tap()
        XCTAssertTrue(
            app.keyboards.firstMatch.waitForNonExistence(timeout: wait),
            "a touch on the chat didn't let the keyboard go"
        )
        try expect(inSight: end, "the answer's end, the keyboard gone,")
        let printed = app.staticTexts.matching(
            NSPredicate(format: "label CONTAINS %@", "test result: ok")
        ).firstMatch
        XCTAssertTrue(printed.exists, "a command's last lines don't show at Normal")
        try shoot("07-chat-read-answer")
        try reveal(said("What changed"), in: timeline)
        XCTAssertTrue(
            toEnd.waitForExistence(timeout: wait),
            "the chat scrolled back offers no way to its end"
        )
        try expect(steady: toEnd, "the button to the chat's end")
        try shoot("07-chat-read-markdown")
        for _ in 0..<12 where toEnd.exists {
            timeline.swipeUp()
        }
        XCTAssertTrue(
            toEnd.waitForNonExistence(timeout: wait),
            "the chat scrolled to its end by hand still offers it"
        )
        try reveal(said("What changed"), in: timeline)
        XCTAssertTrue(toEnd.waitForExistence(timeout: wait))

        let work = app.buttons["chat-work"].firstMatch
        try reveal(work, in: timeline)
        work.tap()
        let thinking = app.buttons.matching(NSPredicate(format: "label == %@", Shown.thinking))
            .firstMatch
        XCTAssertTrue(thinking.waitForExistence(timeout: wait), "the thinking isn't a step")
        thinking.tap()
        let thought = app.staticTexts.matching(
            NSPredicate(format: "label BEGINSWITH %@", Shown.thought)
        ).firstMatch
        XCTAssertTrue(thought.waitForExistence(timeout: wait), "the thought didn't open")
        try shoot("07-chat-read-thought")
        toEnd.tap()
        try expect(inSight: end, "the answer's end, the button touched,")
        XCTAssertTrue(
            toEnd.waitForNonExistence(timeout: wait),
            "the chat at its end still offers it"
        )
        try shoot("07-chat-read-end")

        try chooseVerbosity("Quiet")
        XCTAssertTrue(
            app.buttons["chat-fold"].waitForExistence(timeout: wait),
            "Quiet didn't fold the turn's work"
        )
        XCTAssertTrue(
            printed.waitForNonExistence(timeout: wait),
            "Quiet still shows what a command printed"
        )
        try reveal(app.buttons["chat-fold"], in: timeline)
        try shoot("07-chat-read-quiet")
        try chooseVerbosity("Normal")
        XCTAssertTrue(printed.waitForExistence(timeout: wait), "Normal didn't come back")

        app.pinch(withScale: 0.4, velocity: -2)
        let card = app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH %@", "card-" + Shown.chatPrefix)
        ).firstMatch
        XCTAssertTrue(card.waitForExistence(timeout: wait), "a pinch didn't open the overview")
        XCTAssertTrue(card.isSelected, "the chat's card isn't ringed")
        try shoot("07-chat-read-overview")
        card.tap()
        XCTAssertTrue(card.waitForNonExistence(timeout: wait), "the chat's card didn't open")
        XCTAssertTrue(homeBack.waitForExistence(timeout: wait), "the chat's page isn't at rest")
        try expect(fullScreen: composer, "the chat's card touched")
        try shoot("07-chat-read-back")

        app.buttons["session-menu"].tap()
        app.buttons["Close Chat"].tap()
        try expectHome()
    }

    /// Sets how much of an agent's work a chat shows to the verbosity called `name`, in Settings
    /// from the chat's menu.
    func chooseVerbosity(_ name: String) throws {
        app.buttons["session-menu"].tap()
        app.buttons["Settings"].tap()
        let verbosity = app.buttons["chat-verbosity"]
        XCTAssertTrue(verbosity.waitForExistence(timeout: wait))
        verbosity.tap()
        app.buttons[name].firstMatch.tap()
        app.buttons["close-settings"].tap()
        XCTAssertTrue(verbosity.waitForNonExistence(timeout: wait))
    }

    /// What says `words`, whatever the element that says it, in the app or in `scope`.
    func said(_ words: String, in scope: XCUIElement? = nil) -> XCUIElement {
        (scope ?? app).descendants(matching: .any)
            .matching(NSPredicate(format: "label == %@", words))
            .firstMatch
    }

    /// Waits until `element`, which `what` names, is on the screen where a touch reaches it.
    func expect(inSight element: XCUIElement, _ what: String) throws {
        let inSight = NSPredicate(format: "exists == true AND hittable == true")
        let waited = XCTWaiter.wait(
            for: [XCTNSPredicateExpectation(predicate: inSight, object: element)],
            timeout: wait
        )
        XCTAssertEqual(waited, .completed, "\(what) isn't in sight")
    }

    /// Checks that `element`, which `what` names, stays for two seconds and still answers a
    /// touch's question, as it doesn't while the page lays itself out again and again.
    func expect(steady element: XCUIElement, _ what: String) throws {
        let gone = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "exists == false"),
            object: element
        )
        XCTAssertEqual(
            XCTWaiter.wait(for: [gone], timeout: 2),
            .timedOut,
            "\(what) came and went"
        )
        XCTAssertTrue(element.isHittable, "\(what) doesn't answer")
    }

    /// Scrolls `timeline` back until `element` shows, up to the chat's start.
    func reveal(_ element: XCUIElement, in timeline: XCUIElement) throws {
        for _ in 0..<12 where !(element.exists && element.isHittable) {
            timeline.swipeDown()
        }
        XCTAssertTrue(element.isHittable, "\(element) isn't in the chat")
    }
}

extension Shown {
    /// What the fake agent's turn starts with to think a while, work, and answer in markdown,
    /// and the lines of its thought, the last of which is its step's line.
    static let showMarkdown = "Show your markdown"
    static let thought = "Headings, a list, code and a table say it best."
    static let thinking = "The answer should say what changed, how it was checked, and what's left."
}
