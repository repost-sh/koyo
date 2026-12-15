import XCTest

/// A worktree made and deleted.
extension JourneyTests {
    /// A worktree made from the host's menu, from the branch picked at first, its name previewed
    /// as the branch it makes: a chat opens in it, as the Mac opens one, and the home lists it
    /// under its branch, its page beside main's in the overview. Then deleted from its header
    /// there, its branch with it as the host offers when nothing goes with it, its chat closed
    /// first: the home lists it no more.
    func worktrees(_ look: String) throws {
        try showList()
        let menu = app.buttons[Shown.repoMenu]
        XCTAssertTrue(menu.waitForExistence(timeout: wait))
        menu.tap()
        app.buttons["New Worktree"].firstMatch.tap()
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
        goHome()
        try expectHome()
        let header = app.descendants(matching: .any).matching(
            NSPredicate(format: "label == %@", branch)
        ).firstMatch
        XCTAssertTrue(header.waitForExistence(timeout: wait), "the worktree made isn't listed")
        let chat = listed(Shown.chatPrefix)
            .firstMatch
        XCTAssertTrue(chat.waitForExistence(timeout: wait))
        try pagesAcross(look, branch: branch, chat: named(chat, after: Shown.chatPrefix))

        try showList()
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

    /// The overview of koyo's page, holding more than the screen shows: main's section, a chat,
    /// terminals and the tab, a terminal with a line typed in it, and under it the section of the
    /// worktree `branch` just made, with its chat `chat`; reached by a pinch on the tab, it's the
    /// home's own overview, headed by the repository's name and main's as the list heads them, no
    /// navigation bar and no way back. A drag up scrolls the page, its cards going under the
    /// status bar's soft edge; at its top, a swipe across from a terminal's card, from the chat's
    /// and from between cards each goes to site's page, and a swipe back to koyo; what's said in
    /// the chat elsewhere, and its answer, show on its card as they come. A drag up scrolls koyo's
    /// page to the tab's card again, and a pinch open on it opens the tab, its line still there;
    /// closed, the overview stays without it. A card touched opens what it shows, a chat, a
    /// terminal, the other worktree's chat, each named in the header, and a chat's card looks the
    /// same whichever chat is open, the zoom kept as it goes. Pinched shut, the overview is the
    /// deck (`deck`). What was made for it is closed after.
    func pagesAcross(_ look: String, branch: String, chat made: String) throws {
        let chat = try ask("make-chat")
        let terminals = try (0..<3).map { _ in try ask("open-terminal") }
        let site = try ask("open-terminal site")
        try make("New Terminal")
        let screen = app.textViews["terminal"]
        XCTAssertTrue(screen.waitForExistence(timeout: wait))
        screen.typeText("echo tab-$((40+2))-\(look)\n")
        try expect(screen, shows: "tab-42-\(look)")
        screen.pinch(withScale: 0.3, velocity: -3)
        let project = app.staticTexts["switcher-project"]
        XCTAssertTrue(project.waitForExistence(timeout: wait), "a pinch didn't open the overview")
        try expect(project, says: "koyo")
        XCTAssertTrue(eye.isSelected, "a pinch didn't land on the home's overview")
        XCTAssertFalse(homeBack.exists, "the overview offers a way back")
        XCTAssertFalse(app.navigationBars.firstMatch.exists, "the overview has a navigation bar")
        XCTAssertTrue(
            app.descendants(matching: .any)["repo-koyo"].exists,
            "the repository doesn't head it"
        )
        XCTAssertTrue(app.descendants(matching: .any)["section-main"].exists)
        let ringed = app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH 'card-' AND selected == true")
        ).firstMatch
        XCTAssertTrue(ringed.waitForExistence(timeout: wait), "the tab's card isn't ringed")
        try shoot("13-overview-tall")
        let revealed = ringed.frame.minY
        drag(from: ringed.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)), by: 160)
        XCTAssertGreaterThan(ringed.frame.minY, revealed + 40, "a drag down didn't scroll the page")
        drag(from: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)), by: -190)
        try shoot("13-overview-under-header")

        let middle = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45))
        let terminal = app.buttons["card-" + Shown.terminalPrefix + terminals[0]]
        let chatCard = app.buttons["card-" + Shown.chatPrefix + chat]
        let center = CGVector(dx: 0.5, dy: 0.5)
        let starts: [(String, () -> XCUICoordinate)] = [
            ("a terminal's card", { terminal.coordinate(withNormalizedOffset: center) }),
            ("the chat's card", { chatCard.coordinate(withNormalizedOffset: center) }),
            (
                "between cards",
                {
                    self.app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0))
                        .withOffset(CGVector(dx: 0, dy: chatCard.frame.midY))
                }
            ),
        ]
        for (what, start) in starts {
            drag(from: middle, by: 500)
            let from = start()
            from.press(
                forDuration: 0.05,
                thenDragTo: from.withOffset(CGVector(dx: -260, dy: 0)),
                withVelocity: .fast,
                thenHoldForDuration: 0
            )
            try expect(project, isNot: "koyo", "a swipe across from \(what) didn't turn the page")
            try expect(project, says: "site")
            app.swipeRight()
            try expect(project, says: "koyo")
        }

        drag(from: middle, by: 500)
        let asked = "Is the card live \(look)?"
        XCTAssertEqual(try ask("say-chat \(chat) \(asked)"), "said")
        XCTAssertTrue(
            said(asked).waitForExistence(timeout: wait),
            "the chat's card doesn't show what was said in it elsewhere"
        )
        XCTAssertTrue(
            said("You said: \(asked)").waitForExistence(timeout: wait),
            "the chat's card doesn't show its answer"
        )
        try shoot("13-overview-chat-card")

        drag(from: middle, by: -500)
        XCTAssertLessThan(ringed.frame.minY, revealed + 40, "a drag up didn't scroll the page")
        ringed.pinch(withScale: 2.5, velocity: 3)
        XCTAssertTrue(
            ringed.waitForNonExistence(timeout: wait),
            "a pinch on the ringed card didn't open it"
        )
        try expect(screen, shows: "tab-42-\(look)")
        app.buttons["session-menu"].tap()
        app.buttons["Close Tab"].tap()
        try expectHome()
        try opens(chat: chat, terminal: terminals[0], made: made, branch: branch)
        try deck()
        XCTAssertEqual(try ask("close-chat \(chat)"), "closed")
        for handle in terminals + [site] {
            XCTAssertEqual(try ask("close-terminal \(handle)"), "closed")
        }
    }

    /// Each of three cards touched opens what it shows, named in the header, its page up close
    /// over the whole screen with its composer or its terminal, and back on the overview it's the
    /// ringed one, the page where it stood: the chat `chat`, the terminal `terminal`, and the
    /// chat `made` of the worktree `branch`. The chats' cards, each kept as the other chat was
    /// open, look the same open or not; `chat`'s, a long markdown answer coming to it while it's
    /// drawn, shows the answer's last line, and the same rows where they stood, with no button
    /// back to the end, before and after the terminal beside it opens. The repository's name
    /// stands where the list's stands, at rest and zoomed out of the chat again. Then `chat`'s
    /// card, a long answer streaming in, and its page opened again and asked (`reopens`).
    func opens(chat: String, terminal: String, made: String, branch: String) throws {
        let worktree = app.buttons["worktree-menu"]
        let chatCard = app.buttons["card-" + Shown.chatPrefix + chat]
        XCTAssertEqual(try ask("say-chat \(chat) \(Shown.showMarkdown)"), "said")
        reveal(chatCard)
        try expect(chatCard, showsLast: Shown.answerEnd)
        XCTAssertEqual(repoTitle.frame, listedTitle, "the overview's title stands off the list's")
        let cards = [
            (card: Shown.chatPrefix + chat, place: "main"),
            (card: Shown.terminalPrefix + terminal, place: "main"),
            (card: Shown.chatPrefix + made, place: branch),
        ]
        for (index, (card, place)) in cards.enumerated() {
            let opening = app.buttons["card-" + card]
            let shot = "13-opened-\(index)"
            reveal(opening)
            let stood = repoTitle.frame
            let held = shown(on: chatCard, newest: Shown.answerEnd)
            try shoot("\(shot)-before")
            opening.tap()
            try shoot("\(shot)-zooming")
            XCTAssertTrue(homeBack.waitForExistence(timeout: wait), "\(card) didn't open")
            try expect(worktree, says: place)
            let page =
                card.hasPrefix(Shown.chatPrefix)
                ? app.textFields[Shown.composer] : app.textViews["terminal"]
            try expect(fullScreen: page, card)
            try shoot(shot)
            homeBack.tap()
            try shoot("\(shot)-closing")
            XCTAssertTrue(opening.waitForExistence(timeout: wait))
            XCTAssertTrue(opening.isSelected, "\(card) opened isn't ringed")
            XCTAssertEqual(repoTitle.frame, stood, "zooming out of \(card) moved the page")
            if card == Shown.chatPrefix + chat {
                XCTAssertEqual(
                    repoTitle.frame,
                    listedTitle,
                    "zooming out of \(card) moved the title"
                )
            }
            if card == Shown.terminalPrefix + terminal {
                expect(chatCard, keeps: held, around: card)
            }
        }
        try reopens(chatCard, chat: chat)
    }

    /// The deck, one pinch shut past the overview scrolled down a way, as iOS's app switcher: no
    /// navigation bar and no home bar, a card a repository's overview with its name over it; a
    /// touch off the cards closes it back onto koyo's overview as it stood, its bar drawn as it
    /// was; opened again and swiped across, site's card touched opens site's page, in sight;
    /// shut again and pinched open, back on site's page, in sight; and the overview on koyo's
    /// page again.
    func deck() throws {
        let project = app.staticTexts["switcher-project"]
        let middle = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45))
        drag(from: middle, by: 600)
        drag(from: middle, by: -160)
        let stood = repoTitle.frame
        let bar = project.frame.union(home.frame).union(eye.frame)
        let before = try ScreenPicture()
        app.pinch(withScale: 0.4, velocity: -2)
        let koyo = app.buttons["deck-koyo"]
        let site = app.buttons["deck-site"]
        let sitePage = app.descendants(matching: .any)["repo-site"]
        XCTAssertTrue(koyo.waitForExistence(timeout: wait), "a pinch didn't open the deck")
        XCTAssertTrue(home.waitForNonExistence(timeout: wait), "the deck has the home's bar")
        XCTAssertFalse(app.navigationBars.firstMatch.exists, "the deck has a navigation bar")
        try shoot("14-deck")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.95)).tap()
        XCTAssertTrue(
            koyo.waitForNonExistence(timeout: wait),
            "a touch on the backdrop didn't close the deck"
        )
        try expect(project, says: "koyo")
        XCTAssertTrue(home.waitForExistence(timeout: wait))
        XCTAssertEqual(repoTitle.frame, stood, "the deck closed on the overview moved")
        try expect(drawn: bar, as: before, "the overview's bottom and the home's bar")
        try shoot("14-deck-closed")
        app.pinch(withScale: 0.4, velocity: -2)
        XCTAssertTrue(koyo.waitForExistence(timeout: wait), "a pinch didn't open the deck again")
        app.swipeLeft()
        try shoot("14-deck-swiped")
        XCTAssertTrue(site.waitForExistence(timeout: wait))
        site.tap()
        try expect(project, says: "site")
        try expect(inSight: sitePage, "site's page, its card touched on the deck,")
        try shoot("14-deck-opened-site")
        app.pinch(withScale: 0.4, velocity: -2)
        XCTAssertTrue(site.waitForExistence(timeout: wait), "a pinch didn't open the deck again")
        app.pinch(withScale: 2.5, velocity: 3)
        try expect(project, says: "site")
        try expect(inSight: sitePage, "site's page, pinched open from the deck,")
        app.swipeRight()
        try expect(project, says: "koyo")
    }

    /// iOS's own app switcher, opened by the home indicator's swipe up and hold, kept as the
    /// measure of the deck's; then the app again.
    func appSwitcher() throws {
        let edge = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.998))
        edge.press(
            forDuration: 0.05,
            thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.6)),
            withVelocity: .slow,
            thenHoldForDuration: 1.5
        )
        try shoot("15-ios-app-switcher")
        app.activate()
        XCTAssertTrue(home.waitForExistence(timeout: wait))
    }

    /// Scrolls the page until `card` is wholly in sight, up to the page's top first.
    func reveal(_ card: XCUIElement) {
        let middle = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45))
        drag(from: middle, by: 600)
        for _ in 0..<6 where !(card.isHittable && app.frame.contains(card.frame)) {
            drag(from: middle, by: -250)
        }
    }

    /// Drags a page of the overview `points` down from `start`, slowly and held before it lets
    /// go, so it doesn't glide on.
    func drag(from start: XCUICoordinate, by points: CGFloat) {
        start.press(
            forDuration: 0.05,
            thenDragTo: start.withOffset(CGVector(dx: 0, dy: points)),
            withVelocity: .slow,
            thenHoldForDuration: 0.3
        )
    }

    /// Waits until `element` says something other than `label`, which `what` says it didn't.
    func expect(_ element: XCUIElement, isNot label: String, _ what: String) throws {
        let other = NSPredicate(format: "label != %@", label)
        let waited = XCTWaiter.wait(
            for: [XCTNSPredicateExpectation(predicate: other, object: element)],
            timeout: wait
        )
        XCTAssertEqual(waited, .completed, what)
    }
}
