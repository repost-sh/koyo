import XCTest

/// Where the zoom space stands once a zoom settles, checked from the app's elements, their places,
/// and what the screen draws where the elements say nothing, as how far a page is drawn.
extension JourneyTests {
    /// Checks that the session `what` names is its page up close: `content`, its composer or its
    /// terminal, in a touch's reach, and the page drawn over the whole screen under its header,
    /// its ground running unbroken down the screen's leading edge to the bottom, or to the key bar
    /// over the keyboard; a page stopped part way shows its card's ring there, the overview around
    /// it and its caption.
    func expect(fullScreen content: XCUIElement, _ what: String) throws {
        XCTAssertTrue(content.waitForExistence(timeout: wait), "\(what) shows no page")
        XCTAssertTrue(content.isHittable, "\(what)'s page is out of a touch's reach")
        let keyboard = app.keyboards.firstMatch
        let bottom =
            keyboard.exists ? keyboard.frame.minY - Shown.keyBarRoom : app.frame.maxY - Shown.edge
        let broken = try ScreenPicture().firstBreak(
            down: Shown.edge,
            from: homeBack.frame.maxY + Shown.edge,
            to: bottom
        )
        XCTAssertNil(
            broken,
            broken.map {
                "\(what)'s page stops part way down the screen: its ground, RGB \($0.ground), "
                    + "gives way to RGB \($0.seen) \($0.at) points down"
            } ?? ""
        )
    }

    /// What the chat's card `card` shows of its chat: where the row that says `words` ends, from
    /// the card's top, which says how far its page is scrolled; and whether a button back to the
    /// end stands on it.
    func shown(on card: XCUIElement, newest words: String) -> CardShows {
        let frame = card.frame
        let newest = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label == %@", words))
            .allElementsBoundByIndex
            .filter { $0.frame.midX > frame.minX && $0.frame.midX < frame.maxX }
            .map { $0.frame.maxY - frame.minY }
            .max()
        let toEnd = app.buttons.matching(identifier: "scroll-to-end").allElementsBoundByIndex
            .contains { frame.contains(CGPoint(x: $0.frame.midX, y: $0.frame.midY)) }
        return CardShows(newest: newest, toEnd: toEnd)
    }

    /// Waits until the chat's card `card` shows the row that says `words`, its chat's last line,
    /// wholly on it: a card stands at its chat's end, however its rows came.
    func expect(_ card: XCUIElement, showsLast words: String) throws {
        let shows = NSPredicate { _, _ in
            MainActor.assumeIsolated { self.ends(card, at: words) == 0 }
        }
        let waited = XCTWaiter.wait(
            for: [XCTNSPredicateExpectation(predicate: shows, object: nil)],
            timeout: wait
        )
        let past = ends(card, at: words).map { "ends \($0) points past the card's bottom" }
        XCTAssertEqual(
            waited,
            .completed,
            "\(card) doesn't show its chat's last line: it \(past ?? "isn't on the card")"
        )
    }

    /// How far past the bottom of the chat's card `card` the row that says `words` ends, 0 when
    /// it's wholly on the card; nil when no such row stands in the card's column.
    private func ends(_ card: XCUIElement, at words: String) -> CGFloat? {
        guard card.exists else { return nil }
        let frame = card.frame
        return app.descendants(matching: .any)
            .matching(NSPredicate(format: "label == %@", words))
            .allElementsBoundByIndex
            .filter { $0.frame.midX > frame.minX && $0.frame.midX < frame.maxX }
            .map { max(0, $0.frame.maxY - frame.maxY) + max(0, frame.minY - $0.frame.minY) }
            .min()
    }

    /// Checks that the chat's card `card` shows what it showed, `before`, as the session `what`
    /// names, beside it, was opened and closed again: the same rows where they stood, and no
    /// button back to the end on it.
    func expect(_ card: XCUIElement, keeps before: CardShows, around what: String) {
        let now = shown(on: card, newest: Shown.answerEnd)
        XCTAssertEqual(now, before, "the chat's card changed as \(what) opened and closed")
        XCTAssertFalse(now.toEnd, "the chat's card offers a way to its end")
    }

    /// Waits until the screen shows over `rect` what it showed in `before`, as `what`, which the
    /// app's elements say is there whether it's drawn or not, is drawn again as it was.
    func expect(drawn rect: CGRect, as before: ScreenPicture, _ what: String) throws {
        let same = NSPredicate { _, _ in
            MainActor.assumeIsolated {
                (try? ScreenPicture().difference(from: before, in: rect)).map {
                    $0 < Shown.sameDrawing
                } ?? false
            }
        }
        let waited = XCTWaiter.wait(
            for: [XCTNSPredicateExpectation(predicate: same, object: nil)],
            timeout: wait
        )
        let now = try ScreenPicture().difference(from: before, in: rect)
        XCTAssertEqual(
            waited,
            .completed,
            "\(what) isn't drawn as it was: its colours differ from before by \(now) on average"
        )
    }

    /// The repository's name over the overview's page, which a zoom out leaves where it stood.
    var repoTitle: XCUIElement { app.descendants(matching: .any)["repo-koyo"] }

    /// The chat `chat`'s card, `card`, drawn again by the zooms before it, as a long answer streams
    /// into it: it comes to show the answer's last line. Opened again, its page shows that line at
    /// its bottom over the composer; asked something, the message sent, then the answer's last
    /// line, stand there; then back on the overview.
    func reopens(_ card: XCUIElement, chat: String) throws {
        XCTAssertEqual(try ask("say-chat \(chat) \(Shown.streamed)"), "said")
        reveal(card)
        try expect(card, showsLast: Shown.streamEnd)
        try shoot("13-streamed-card")
        card.tap()
        let composer = app.textFields[Shown.composer]
        XCTAssertTrue(homeBack.waitForExistence(timeout: wait), "the chat's card didn't open")
        try expect(newest: Shown.streamEnd, over: composer, "the long chat opened again's last row")
        try shoot("13-reopened")
        let asked = "Is it at its end?"
        composer.tap()
        composer.typeText(asked)
        app.buttons["Send"].tap()
        try shoot("13-reopened-sent")
        try expect(newest: asked, over: composer, "the message sent")
        let answer = "You said: \(asked)"
        try expect(newest: answer, under: asked, over: composer, "the answer's last line")
        try shoot("13-reopened-asked")
        let timeline = app.scrollViews["chat-timeline"]
        timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.02, dy: 0.5)).tap()
        XCTAssertTrue(
            app.keyboards.firstMatch.waitForNonExistence(timeout: wait),
            "a touch on the chat didn't let the keyboard go"
        )
        homeBack.tap()
        XCTAssertTrue(card.waitForExistence(timeout: wait), "the overview didn't come back")
    }

    /// Waits until the newest row of the chat up close that says `words`, the lowest, stands
    /// wholly in sight between the header and the top of the composer's field, `composer`, under
    /// the newest that says `under` when that's given; and says where it stood when it doesn't.
    func expect(
        newest words: String,
        under: String? = nil,
        over composer: XCUIElement,
        _ what: String
    ) throws {
        let standing = NSPredicate { _, _ in
            MainActor.assumeIsolated {
                self.stands(newest: words, under: under, over: composer) == nil
            }
        }
        let waited = XCTWaiter.wait(
            for: [XCTNSPredicateExpectation(predicate: standing, object: nil)],
            timeout: wait
        )
        let seen = stands(newest: words, under: under, over: composer) ?? "it stands there now"
        XCTAssertEqual(waited, .completed, "\(what) isn't in sight over the composer: \(seen)")
    }

    /// What's wrong with where the newest row of the chat saying `words` stands, as
    /// `expect(newest:)` wants it; nil when it stands there.
    private func stands(
        newest words: String,
        under: String?,
        over composer: XCUIElement
    ) -> String? {
        let lowest = { (label: String) -> CGRect? in
            self.app.descendants(matching: .any)
                .matching(NSPredicate(format: "label == %@", label))
                .allElementsBoundByIndex
                .map(\.frame)
                .max { $0.maxY < $1.maxY }
        }
        guard let row = lowest(words) else { return "no row says it" }
        guard composer.exists else { return "the composer is gone" }
        let top = homeBack.exists ? homeBack.frame.maxY : app.frame.minY
        let bottom = composer.frame.minY
        if let under, let above = lowest(under), row.minY < above.maxY {
            return "it ends at \(row.maxY), over the newest \(under) ending at \(above.maxY)"
        }
        if row.maxY > bottom || row.minY < top {
            return "it stands from \(row.minY) to \(row.maxY), with room from \(top) to \(bottom)"
        }
        return nil
    }
}

/// What a chat's card shows of its chat (`JourneyTests.shown`).
struct CardShows: Equatable {
    let newest: CGFloat?
    let toEnd: Bool
}

extension Shown {
    /// How far in from the screen's leading edge, and from the header and the bottom, a page's
    /// ground is looked for; and the room the key bar takes over the keyboard.
    static let edge: CGFloat = 3
    static let keyBarRoom: CGFloat = 100
    /// How far two pictures of the same drawing may differ, as a mean of their colours'
    /// differences.
    static let sameDrawing = 6.0
    /// What the fake agent's markdown answer ends with.
    static let answerEnd = "The test run"
    /// What has the fake agent stream a long answer, forty words a paragraph, and the answer's last
    /// paragraph.
    static let streamed = "Stream 40 tokens a second for 6 seconds"
    static let streamEnd = (200..<240).map { "word\($0)" }.joined(separator: " ")
}
