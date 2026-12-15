import XCTest

/// The sessions: followed from another device, chats, and terminals.
extension JourneyTests {
    /// The home follows its host: a chat and a terminal another device makes there appear under
    /// their repository and their worktree, beside its host's badge, and leave as that device
    /// closes them. The eye shows the same sessions as the overview's live cards, in place, the
    /// repository's name where the list's stands, and the home stays so once the app starts
    /// again; the eye shows the list again.
    func follows() throws {
        let thread = try ask("make-chat")
        let chat = app.buttons[Shown.chatPrefix + thread]
        XCTAssertTrue(chat.waitForExistence(timeout: wait), "a chat made elsewhere isn't listed")
        let handle = try ask("open-terminal")
        let terminal = app.buttons[Shown.terminalPrefix + handle]
        XCTAssertTrue(
            terminal.waitForExistence(timeout: wait),
            "a terminal opened elsewhere isn't listed"
        )
        XCTAssertTrue(
            app.buttons["new-koyo-main"].exists,
            "the worktree with sessions open isn't listed"
        )
        XCTAssertTrue(
            app.descendants(matching: .any)["badge-koyo-macbook"].exists,
            "the worktree has no badge of its machine"
        )
        try shoot("06-home-sessions")
        listedTitle = repoTitle.frame
        eye.tap()
        let card = app.buttons["card-" + Shown.chatPrefix + thread]
        XCTAssertTrue(card.waitForExistence(timeout: wait), "the eye shows no card of the chat")
        XCTAssertEqual(repoTitle.frame, listedTitle, "the overview's title stands off the list's")
        XCTAssertTrue(eye.isSelected)
        XCTAssertFalse(homeBack.exists, "the eye's overview offers a way back")
        try shoot("06-home-overview")
        app.terminate()
        app.launch()
        XCTAssertTrue(card.waitForExistence(timeout: wait), "the home's overview wasn't kept")
        XCTAssertTrue(eye.isSelected)
        try shoot("06-home-overview-kept")
        eye.tap()
        XCTAssertTrue(chat.waitForExistence(timeout: wait), "the eye didn't show the list again")
        XCTAssertEqual(try ask("close-chat \(thread)"), "closed")
        XCTAssertEqual(try ask("close-terminal \(handle)"), "closed")
        XCTAssertTrue(
            chat.waitForNonExistence(timeout: wait),
            "a chat closed elsewhere is still listed"
        )
        XCTAssertTrue(
            terminal.waitForNonExistence(timeout: wait),
            "a terminal closed elsewhere is still listed"
        )
    }

    /// A chat made, ready to type, set to another of its agent's models and an effort that
    /// model has, said something to, answered, and closed from here. Another made and written in
    /// without sending, left, opened again with what was written kept, and closed on another
    /// device: its screen leaves by itself.
    func chats(_ look: String) throws {
        XCTAssertTrue(app.staticTexts["No sessions"].waitForExistence(timeout: wait))
        try make("New Chat")
        let composer = app.textFields[Shown.composer]
        XCTAssertTrue(composer.waitForExistence(timeout: wait))
        XCTAssertTrue(
            app.keyboards.firstMatch.waitForExistence(timeout: wait),
            "a new chat isn't ready to type"
        )
        try sets()
        let said = "Is it on, \(look)?"
        composer.typeText(said)
        app.buttons["Send"].tap()
        XCTAssertTrue(app.staticTexts["You said: \(said)"].waitForExistence(timeout: wait))
        XCTAssertTrue(app.staticTexts[said].exists)
        try shoot("07-chat")
        app.buttons["session-menu"].tap()
        app.buttons["Close Chat"].tap()
        try expectHome()
        let first = app.buttons.matching(NSPredicate(format: "label == %@", said)).firstMatch
        XCTAssertFalse(first.exists, "the chat closed here is still listed")

        try make("New Chat")
        XCTAssertTrue(composer.waitForExistence(timeout: wait))
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: wait))
        let written = "kept \(look)"
        composer.typeText(written)
        goHome()
        let listed = listed(Shown.chatPrefix)
            .firstMatch
        XCTAssertTrue(listed.waitForExistence(timeout: wait))
        let thread = named(listed, after: Shown.chatPrefix)
        listed.tap()
        XCTAssertTrue(composer.waitForExistence(timeout: wait))
        XCTAssertEqual(composer.value as? String, written, "what was written didn't stay")
        XCTAssertEqual(try ask("close-chat \(thread)"), "closed")
        XCTAssertTrue(
            composer.waitForNonExistence(timeout: wait),
            "the chat closed elsewhere stays on screen"
        )
        try expectHome()
        XCTAssertTrue(
            listed.waitForNonExistence(timeout: wait),
            "the chat closed elsewhere is still listed"
        )
    }

    /// The new chat on the model of its agent's that can't run in Auto, its effort chip then
    /// offering only that model's efforts, and set to the most of them. Each chip says it once
    /// the host has the chat set so.
    func sets() throws {
        let model = app.buttons[Shown.chatModel]
        XCTAssertTrue(model.waitForExistence(timeout: wait), "the composer offers no model")
        XCTAssertEqual(model.label, "Fake Deep", "the chat isn't on its agent's first model")
        try shoot("07-chat-composer")
        model.tap()
        app.buttons["Fake Quick"].tap()
        try expect(model, says: "Fake Quick")
        let effort = app.buttons[Shown.chatEffort]
        effort.tap()
        XCTAssertTrue(app.buttons["High"].waitForExistence(timeout: wait))
        XCTAssertFalse(app.buttons["Medium"].exists, "an effort the model hasn't is offered")
        try shoot("07-chat-efforts")
        app.buttons["High"].tap()
        try expect(effort, says: "High")
        XCTAssertEqual(app.buttons[Shown.chatPermission].label, "Ask")
        try shoot("07-chat-set")
    }

    /// A terminal made and attached, `echo` typed and its output on the screen; output printed
    /// past its screen, dragged back through, typed into, back at the bottom, and pinched to the
    /// overview and opened again; Control held on the key bar and `u` typed, which clears what was
    /// typed; a button of a program that tracks the mouse tapped; its host's gateway stopped, the
    /// screen saying so and what's typed meanwhile going nowhere, then back; again once the app
    /// was put away and brought back; found ringed in the switcher; then closed here once the
    /// Mac's question is answered. Another made, then closed on another device: its screen leaves
    /// by itself. Each line is this run's own, the output told from the command by the sum the
    /// shell works out.
    func terminals(_ look: String) throws {
        let listed = listed(Shown.terminalPrefix)
        let before = listed.count
        try make("New Terminal")
        let screen = app.textViews["terminal"]
        XCTAssertTrue(screen.waitForExistence(timeout: wait))
        screen.typeText("echo koyo-$((40+2))-\(look)\n")
        try expect(screen, shows: "koyo-42-\(look)")
        try shoot("08-terminal")
        try scrollsBack(screen, look)
        screen.typeText("echo cleared-$((40+2))-\(look)")
        app.buttons["key-ctrl"].tap()
        XCTAssertTrue(app.buttons["key-ctrl"].isSelected, "Control isn't shown held")
        screen.typeText("u")
        XCTAssertFalse(app.buttons["key-ctrl"].isSelected, "Control is still held after a key")
        screen.typeText("echo kept-$((40+2))-\(look)\n")
        try expect(screen, shows: "kept-42-\(look)")
        try expect(screen, lacks: "cleared-42-\(look)")
        app.buttons["key-keyboard"].tap()
        XCTAssertTrue(
            app.keyboards.firstMatch.waitForNonExistence(timeout: wait),
            "the keyboard didn't go away"
        )
        XCTAssertFalse(app.buttons["key-ctrl"].exists, "the key bar stayed without the keyboard")
        try shoot("08-terminal-keyboard-away")
        try taps(screen)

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
        goHome()
        try showList()
        let made = listed.element(boundBy: before)
        XCTAssertTrue(made.waitForExistence(timeout: wait))
        let handle = named(made, after: Shown.terminalPrefix)
        try findsInOverview(handle).tap()
        XCTAssertTrue(screen.waitForExistence(timeout: wait))
        try expect(screen, shows: "back-42-\(look)")
        app.buttons["session-menu"].tap()
        app.buttons["Close Tab"].tap()
        let confirm = app.buttons["confirm-close"].firstMatch
        XCTAssertTrue(confirm.waitForExistence(timeout: wait))
        try shoot("10-close-busy-terminal")
        confirm.tap()
        try showList()
        XCTAssertTrue(
            made.waitForNonExistence(timeout: wait),
            "the terminal closed is still listed"
        )

        try make("New Terminal")
        XCTAssertTrue(screen.waitForExistence(timeout: wait))
        goHome()
        let other = listed.element(boundBy: before)
        XCTAssertTrue(other.waitForExistence(timeout: wait))
        let closing = named(other, after: Shown.terminalPrefix)
        other.tap()
        XCTAssertTrue(screen.waitForExistence(timeout: wait))
        XCTAssertEqual(try ask("close-terminal \(closing)"), "closed")
        XCTAssertTrue(
            screen.waitForNonExistence(timeout: wait),
            "the terminal closed elsewhere stays on screen"
        )
        try expectHome()
        XCTAssertTrue(
            other.waitForNonExistence(timeout: wait),
            "the terminal closed elsewhere is still listed"
        )
    }

    /// The terminal `handle` found ringed in the home's overview, as the eye shows it, on every host
    /// and on the one picked in the filter, then on every host again: its card.
    func findsInOverview(_ handle: String) throws -> XCUIElement {
        eye.tap()
        let card = app.buttons["card-" + Shown.terminalPrefix + handle]
        XCTAssertTrue(
            card.waitForExistence(timeout: wait),
            "the switcher has no card of the terminal"
        )
        XCTAssertTrue(card.isSelected, "the terminal shown last isn't ringed")
        try shoot("09-switcher")
        app.buttons["filter"].tap()
        XCTAssertTrue(app.buttons["Add Host"].waitForExistence(timeout: wait))
        XCTAssertTrue(app.buttons["All Hosts"].isSelected, "All Hosts isn't the host shown")
        try shoot("09-switcher-hosts")
        app.buttons["koyo-macbook"].firstMatch.tap()
        XCTAssertTrue(card.waitForExistence(timeout: wait), "one host shows none of its cards")
        try shoot("09-switcher-one-host")
        app.buttons["filter"].tap()
        XCTAssertTrue(app.buttons["koyo-macbook"].firstMatch.isSelected, "the host isn't picked")
        app.buttons["All Hosts"].tap()
        return card
    }

    /// The terminal's output printed past its screen, then a finger dragging the screen down,
    /// slowly and held still before it lets go, so it doesn't glide: the screen scrolls back
    /// through its history, the keyboard staying up, as the drag stops short of it; then a drag
    /// down into the keyboard takes the keyboard with it, the last line printed staying out of
    /// view below though the keyboard left the screen taller. Touched, it has the keyboard again;
    /// typed into, it's back at the bottom, what's typed showing. Pinched shut, it zooms out to
    /// the overview, and its card opens it again.
    func scrollsBack(_ screen: XCUIElement, _ look: String) throws {
        let last = "scroll-200-\(look)"
        screen.typeText("seq -f 'scroll-%g-\(look)' 200\n")
        try expect(screen, shows: last)
        try shoot("08-terminal-printed")
        let back = NSPredicate { element, _ in
            let lines = ((element as? any XCUIElementAttributes)?.value as? String ?? "")
                .split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }
            return lines.contains { $0.hasPrefix("scroll-") && $0.hasSuffix("-\(look)") }
                && !lines.contains(last)
        }
        screen.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3)).press(
            forDuration: 0.1,
            thenDragTo: screen.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.7)),
            withVelocity: .slow,
            thenHoldForDuration: 0.5
        )
        wait(for: [expectation(for: back, evaluatedWith: screen)], timeout: wait)
        XCTAssertTrue(app.keyboards.firstMatch.exists, "a drag short of the keyboard put it away")
        screen.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(
            forDuration: 0.1,
            thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.98)),
            withVelocity: .slow,
            thenHoldForDuration: 0.5
        )
        XCTAssertTrue(
            app.keyboards.firstMatch.waitForNonExistence(timeout: wait),
            "a drag down into the keyboard didn't take it away"
        )
        wait(for: [expectation(for: back, evaluatedWith: screen)], timeout: wait)
        try shoot("08-terminal-scrolled-back")
        screen.tap()
        XCTAssertTrue(
            app.keyboards.firstMatch.waitForExistence(timeout: wait),
            "the keyboard didn't come back"
        )
        screen.typeText("echo bottom-$((40+2))-\(look)\n")
        try expect(screen, shows: "bottom-42-\(look)")

        screen.pinch(withScale: 0.3, velocity: -3)
        let card = app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH %@", "card-" + Shown.terminalPrefix)
        ).firstMatch
        XCTAssertTrue(card.waitForExistence(timeout: wait), "a pinch didn't zoom out")
        card.tap()
        XCTAssertTrue(screen.waitForExistence(timeout: wait))
        screen.tap()
        XCTAssertTrue(
            app.keyboards.firstMatch.waitForExistence(timeout: wait),
            "the keyboard didn't come back"
        )
    }

    /// The screen tapped, its keyboard away: the keyboard and the key bar come back. Then a
    /// program that tracks the mouse, showing a button at the top left of its screen and waiting
    /// for a click: tapped there, it's told of a click on the button, and the keyboard stays up.
    func taps(_ screen: XCUIElement) throws {
        screen.tap()
        XCTAssertTrue(
            app.keyboards.firstMatch.waitForExistence(timeout: wait),
            "the keyboard didn't come back"
        )
        XCTAssertTrue(
            app.buttons["key-ctrl"].waitForExistence(timeout: wait),
            "the key bar didn't come back"
        )
        let button =
            "stty -icanon -echo min 1; printf \"\\033[?1000h\\033[?1006h[ OK ]\"; s=; "
            + "while c=$(dd bs=1 count=1 2>/dev/null); do s=$s$c; [ \"$c\" = m ] && break; done; "
            + "stty sane; printf \"\\033[?1000l\\033[?1006l\\n\"; "
            + "case $s in *\"<0;\"[1-6]\";1M\"*) echo clicked-$((40+2));; *) echo missed;; esac"
        screen.typeText("clear; sh -c '\(button)'\n")
        try expect(screen, shows: "[ OK ]")
        screen.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 12, dy: 6)).tap()
        try expect(screen, shows: "clicked-42")
        XCTAssertTrue(
            app.keyboards.firstMatch.exists,
            "a click on the program put the keyboard away"
        )
    }
}
