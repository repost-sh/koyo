import Foundation
import KoyoPhone
import Testing

@testable import KoyoWire

/// The Swift mirror of the core's values reads what the core writes and writes what it reads.
struct WireTests {
    private let host = DeviceKey(hex: String(repeating: "07", count: 32))

    @Test func everyRequestIsWrittenAsTheCoreWritesIt() throws {
        let project = "/Users/me/koyo"
        let respond = { (response: AgentResponse) in
            PhoneRequest.respond(
                host: host,
                respond: .init(threadId: "thread-1", requestId: "request-1", response: response)
            )
        }
        let start = WorktreeStart.newBranch(base: .local("main"), prefix: "me")
        let key = Project.Key.remote("github.com/me/koyo")
        let ours: [PhoneRequest] =
            [
                .join(code: "KOYO:100.101.102.103:6278/48219937"),
                .remove(device: DeviceKey(hex: String(repeating: "08", count: 32))),
                .projects(host: host),
                .threads(host: host),
                .createThread(host: host, cwd: project),
                .openThread(host: host, thread: "thread-1"),
            ] + composerRequests(in: project) + [
                .leaveThread(host: host, thread: "thread-1"),
                .readThread(host: host, thread: "thread-1"),
                .closeThread(host: host, thread: "thread-1"),
                .send(
                    host: host,
                    thread: "thread-1",
                    text: "Look at this",
                    files: [
                        FileToSend(path: "/tmp/photo.jpg", name: "photo.jpg", mime: "image/jpeg")
                    ]
                ),
                .stop(host: host, thread: "thread-1"),
            ] + queueActs.map { .queue(host: host, thread: "thread-1", act: $0) } + [
                .chatVerbosity(preset: .quiet),
                respond(.approval(.allowSession, message: nil)),
                respond(.approval(.deny, message: "Not that one")),
                respond(.question(answers: ["q1": ["Yes"]])),
                respond(.plan(.implement)),
                .terminals(host: host),
                .openTerminal(host: host, worktree: project),
            ] + terminalActs.map { .terminal(host: host, terminal: "term_1", act: $0) } + [
                .branches(host: host, project: project, prefix: .githubUser),
                .branches(host: host, project: project, prefix: .custom("me")),
                .servers(host: host),
                .preview(name: "Fix login", start: start, folder: "/Users/me/koyo/workspaces/koyo"),
                .preview(
                    name: "Fix login",
                    start: .existing(.remote(remote: "origin", branch: "fix-login")),
                    folder: "/Users/me/koyo/workspaces/koyo"
                ),
                .offeredFiles(host: host, project: project),
                .createWorktree(
                    host: host,
                    project: project,
                    key: key,
                    projectName: "koyo",
                    name: "Fix login",
                    start: start,
                    on: .host
                ),
                .createWorktree(
                    host: host,
                    project: project,
                    key: key,
                    projectName: "koyo",
                    name: "Fix login",
                    start: start,
                    on: .cloud(
                        server: DeviceKey(hex: String(repeating: "09", count: 32)),
                        files: [".env"]
                    )
                ),
                .inspectWorktree(
                    host: host,
                    project: project,
                    worktree: "/Users/me/koyo-fix-login"
                ),
                .deleteWorktree(
                    host: host,
                    project: project,
                    worktree: "/Users/me/koyo-fix-login",
                    loss: Loss(
                        head: .branch("me/fix-login"),
                        tip: "0123abcd",
                        changes: ["notes.txt"],
                        ignored: [],
                        unmerged: 0,
                        madeHere: true
                    ),
                    deleteBranch: true
                ),
            ] + layoutRequests()
        let theirs = try #require(try Fixtures.json("requests.json") as? [NSObject])
        #expect(ours.count == theirs.count)
        for (request, written) in zip(ours, theirs) {
            let mine = try JSONSerialization.jsonObject(with: JSONEncoder.wire.encode(request))
            #expect((mine as? NSObject) == written, "\(request) is written otherwise")
        }
    }

    /// What the phone does to a chat's queue.
    private var queueActs: [QueueAct] {
        [
            .resume, .clear, .sendNow(run: "run-2"), .remove(run: "run-2"),
            .edit(run: "run-2", text: "Look at that"),
        ]
    }

    /// What the phone does to an attached terminal.
    private var terminalActs: [TerminalAct] {
        let grid = Grid(cols: 80, rows: 24, cellWidthPx: 9, cellHeightPx: 18)
        return [
            .attach(grid), .type("ls\n"), .key("ctrl+c"), .paste("pasted"), .click(col: 1, row: 2),
            .wheel(rows: -3, col: 4, row: 10), .resize(grid),
            .colors(TerminalColors(foreground: 0xffffff, background: 0x1c1a2b)), .detach, .watch,
            .unwatch, .close,
        ]
    }

    /// What the phone asks of a Mac's layout, settings and look.
    private func layoutRequests() -> [PhoneRequest] {
        let worktree = "0193b6a2-7c41-7d55-9f30-2a8c4e1d0b77"
        return [
            .layout(host: host, worktree: worktree),
            .leaveLayout(host: host, worktree: worktree),
            .checkout(host: host, worktree: worktree),
            .leaveCheckout(host: host, worktree: worktree),
            .pane(host: host, act: .split(pane: 4, edge: .right, with: .terminal("term_1"))),
            .pane(host: host, act: .split(pane: 4, edge: .right, with: .chat("thread-1"))),
            .pane(host: host, act: .close(pane: 4, discard: true)),
            .pane(host: host, act: .closeTab(pane: 4, discard: false)),
            .pane(host: host, act: .reopen(closed: 12)),
            .pane(host: host, act: .moveTab(pane: 4, to: 0)),
            .settings(host: host),
            .look(host: host),
        ]
    }

    /// What a chat's composer asks, in `project`: what its agent offers, then the chat set to a
    /// model with its effort back to its agent's and Accept edits, then to Extra high alone.
    private func composerRequests(in project: String) -> [PhoneRequest] {
        var set = ThreadChange(thread: "thread-1")
        set.model = .some("claude-opus-5-5")
        set.effort = .some(nil)
        set.permission = .some(.acceptEdits)
        var harder = ThreadChange(thread: "thread-1")
        harder.effort = .some(.xhigh)
        return [
            .catalog(host: host, cwd: project, provider: "claude"),
            .updateThread(host: host, params: set),
            .updateThread(host: host, params: harder),
        ]
    }

    @Test func theStatesThePhoneGoesThroughRead() throws {
        #expect(try Fixtures.decode(Update.self, "state-alone.json") == .state(.alone))
        #expect(try Fixtures.decode(Update.self, "state-removed.json") == .state(.removed))
        guard
            case .state(.member(let devices, _)) = try Fixtures.decode(
                Update.self,
                "state-member.json"
            )
        else {
            Issue.record("a member's state didn't read as one")
            return
        }
        let host = try #require(devices.first { $0.state == .connected })
        #expect(host.name == "koyo-macbook")
        #expect(host.address?.hasPrefix("127.0.0.1:") == true)
        #expect(host.system == .macOS)
        #expect(devices.contains { $0.state == .thisDevice && $0.address == nil })
    }

    @Test func aHostLostIsReconnectingThenOffline() throws {
        for (name, stands) in [
            ("state-reconnecting.json", DeviceState.reconnecting), ("state-offline.json", .offline),
        ] {
            guard case .state(.member(let devices, _)) = try Fixtures.decode(Update.self, name)
            else {
                Issue.record("\(name) isn't a member's state")
                continue
            }
            #expect(devices.first { $0.name == "koyo-macbook" }?.state == stands)
        }
    }

    @Test func everyDeviceStateAndServiceStateReads() throws {
        guard
            case .state(.member(let devices, _)) = try Fixtures.decode(
                Update.self,
                "state-every.json"
            )
        else {
            Issue.record("the pool of every state didn't read")
            return
        }
        #expect(
            devices.map(\.state) == [
                .thisDevice, .connected, .offline, .connected, .notAHost, .reconnecting,
                .setUpAgain,
            ]
        )
        let older = Build(release: "1.9.0", commit: "0123456789abcdef0123456789abcdef01234567")
        #expect(devices[1].build == older)
        #expect(
            devices.map(\.system) == [.iOS, .macOS, .macOS, .linux, .iOS, .macOS, .macOS]
        )
        #expect(
            devices[1].services == [
                .terminals: .online, .chats: .offline, .workspace: .behind(build: older),
                .app: .offline,
            ]
        )
    }

    @Test func everyAnswerReads() throws {
        func answer(_ name: String) throws -> Answer {
            try Fixtures.decode(Outcome.self, name).result.get()
        }
        for done in [
            "answer-done.json", "answer-projects.json", "answer-opened.json", "answer-stopped.json",
            "answer-left.json", "answer-closed.json",
            "answer-removed.json",
        ] {
            #expect(try answer(done) == .done, "\(done)")
        }
        guard case .threads(let closed) = try answer("answer-threads-closed.json") else {
            Issue.record("the threads after closing one didn't read")
            return
        }
        #expect(closed.map(\.tabOpen) == [false])
        guard
            case .projects(let projects) = try Fixtures.decode(Update.self, "update-projects.json"),
            case .threads(let threads) = try answer("answer-threads.json"),
            case .thread(let thread) = try answer("answer-thread.json"),
            case .thread(_, let opened) = try Fixtures.decode(
                Update.self,
                "update-thread-opened.json"
            ),
            case .terminal(let terminal) = try answer("answer-terminal.json"),
            case .terminals(let terminals) = try answer("answer-terminals.json")
        else {
            Issue.record("an answer read as another")
            return
        }
        #expect(threads.map(\.id) == [thread.id])
        #expect(thread.tabOpen && opened.thread.tabOpen)
        #expect(opened.id == thread.id && opened.rows.isEmpty)
        #expect(terminals.map(\.record.handle) == [terminal.handle])
        #expect(terminal.worktree?.path == projects.first?.worktrees.first?.path)
    }

    /// What a chat's agent offers reads, and so does the chat set from it.
    @Test func aChatsCatalogAndTheChatSetFromItRead() throws {
        func answer(_ name: String) throws -> Answer {
            try Fixtures.decode(Outcome.self, name).result.get()
        }
        guard case .catalog = try answer("answer-catalog.json"),
            case .thread = try answer("answer-updated.json")
        else {
            Issue.record("a chat's catalog or its change read as another answer")
            return
        }
    }

    /// New Worktree's and Delete's answers read, and what deleting loses is handed back as the
    /// core wrote it.
    @Test func newWorktreeAndDeleteAnswersRead() throws {
        func answer(_ name: String) throws -> Answer {
            try Fixtures.decode(Outcome.self, name).result.get()
        }
        guard case .branches(let bases) = try answer("answer-branches.json"),
            case .servers(let servers) = try answer("answer-servers.json"),
            case .preview(let preview) = try answer("answer-preview.json"),
            case .offeredFiles(let files) = try answer("answer-offered-files.json"),
            case .created(let made) = try answer("answer-created.json"),
            case .inspected(let deleting) = try answer("answer-inspected.json"),
            case .deleted(let kept) = try answer("answer-deleted.json")
        else {
            Issue.record("a worktree's answer read as another")
            return
        }
        let base = try #require(bases.default)
        #expect(bases.branches.map(\.branch).contains(base))
        #expect(bases.branches.allSatisfy { $0.noEnvironment?.hasPrefix($0.branch.shown) ?? true })
        #expect(!bases.folder.isEmpty && servers.isEmpty && files.isEmpty)
        #expect(!made.main && made.path.hasPrefix(bases.folder))
        #expect(preview?.branch == "fix-login" && preview?.folder?.hasPrefix(bases.folder) == true)
        #expect(deleting.loss.head == made.head && deleting.deleteBranch)
        #expect(deleting.said.lines.first == deleting.said.changes)
        let branch = try #require(deleting.said.branch)
        #expect(branch.name == made.head.shown && !branch.warns && !branch.note.isEmpty)
        #expect(made.ready && made.said == nil)
        #expect(kept == nil)
        let written = try #require(try Fixtures.json("answer-inspected.json") as? [String: Any])
        let loss = try #require(
            ((written["Ok"] as? [String: Any])?["inspected"] as? [String: Any])?["loss"]
                as? NSObject
        )
        let handed =
            try JSONSerialization.jsonObject(with: JSONEncoder.wire.encode(deleting.loss))
            as? NSObject
        #expect(handed == loss)
    }

    /// An answer streams in as only its text, naming the item it grows, which the chat holds.
    @Test func anAnswerStreamsInAsTheTextItGrowsBy() throws {
        guard
            case .threadAppended(let grown) = try Fixtures.decode(
                Update.self,
                "update-thread-appended.json"
            ),
            case .thread(let host, let said) = try Fixtures.decode(
                Update.self,
                "update-thread-said.json"
            )
        else {
            Issue.record("the answer streaming in didn't read")
            return
        }
        #expect(grown.host == host && grown.thread == said.id)
        let item = try #require(said.items.first { $0.id == grown.item })
        guard case .assistantText(let text) = item.body,
            case .assistantText(let longer) = item.appending(grown.text).body
        else {
            Issue.record("the item grown isn't an answer: \(item)")
            return
        }
        #expect(text.hasPrefix(grown.text) && longer == text + grown.text)
    }

    @Test func aChatsRowsNameItsItemsAndRuns() throws {
        guard
            case .thread(_, let said) = try Fixtures.decode(Update.self, "update-thread-said.json"),
            case .thread(_, let worked) = try Fixtures.decode(
                Update.self,
                "update-thread-work.json"
            )
        else {
            Issue.record("a chat's update didn't read")
            return
        }
        guard case .answer(let item, _, true) = said.rows.last?.kind,
            case .assistantText(let text) = said.items[item].body
        else {
            Issue.record("the last row isn't the answer: \(said.rows)")
            return
        }
        #expect(text == "You said: Is it on?")
        #expect(said.rows.allSatisfy { $0.words.line == nil && $0.words.lines.isEmpty })
        #expect(worked.items.contains { if case .tool = $0.body { true } else { false } })
        #expect(worked.items.contains { if case .todos = $0.body { true } else { false } })
        #expect(!worked.isWorking)
    }

    /// At the Mac's default verbosity, Normal, a settled turn's work stays out in the open: what
    /// shows only its line goes together in a row, and an edit, a command and the to-dos each
    /// have a row of their own, showing their diff, the last lines of what it printed, the list.
    @Test func aChatsWorkShowsAsTheVerbosityChose() throws {
        guard
            case .thread(_, let worked) = try Fixtures.decode(
                Update.self,
                "update-thread-work.json"
            )
        else {
            Issue.record("a chat's update didn't read")
            return
        }
        #expect(!worked.rows.contains { if case .fold = $0.kind { true } else { false } })
        let shown = worked.rows.flatMap { row in
            row.work.map { (worked.items[$0.item], $0.shows, row.work.count) }
        }
        let family = { (item: Item) -> String? in
            if case .tool(let tool) = item.body { tool.family } else { nil }
        }
        let edits = shown.filter { family($0.0) == "edit" }
        #expect(!edits.isEmpty)
        #expect(edits.allSatisfy { $0.1 == .all && $0.2 == 1 })
        #expect(shown.filter { family($0.0) == "command" }.map(\.1) == [.preview])
        #expect(shown.filter { family($0.0) == "read" }.map(\.1) == [.line])
    }

    /// At Quiet, the same turn's work folds into one line, opening on a line for each of its
    /// steps, each showing its line alone.
    @Test func aQuietChatFoldsATurnsWork() throws {
        guard
            case .thread(_, let quiet) = try Fixtures.decode(
                Update.self,
                "update-thread-quiet.json"
            )
        else {
            Issue.record("a chat's update didn't read")
            return
        }
        let folds = quiet.rows.filter { if case .fold = $0.kind { true } else { false } }
        let fold = try #require(folds.first)
        #expect(folds.count == 1)
        #expect(fold.words.line?.hasPrefix("Worked") == true)
        #expect(fold.work.contains { $0.line == "Read src/lines.rs" })
        #expect(fold.work.allSatisfy { $0.shows == .line })
        #expect(!quiet.rows.contains { if case .work = $0.kind { true } else { false } })
    }

    @Test func thePoolsProjectsReadEachWorktreeWithItsHost() throws {
        guard
            case .projects(let projects) = try Fixtures.decode(Update.self, "update-projects.json"),
            case .state(.member(let devices, _)) = try Fixtures.decode(
                Update.self,
                "state-member.json"
            )
        else {
            Issue.record("the projects or the host didn't read")
            return
        }
        let host = try #require(devices.first { $0.state == .connected })
        #expect(projects.map(\.name) == ["koyo", "site"])
        #expect(Set(projects.map(\.key)).count == 2)
        let koyo = try #require(projects.first)
        #expect(koyo.worktrees.map(\.head) == [.branch("main"), .branch("side")])
        #expect(koyo.worktrees.map(\.main) == [true, false])
        let worktrees = projects.flatMap(\.worktrees)
        #expect(worktrees.allSatisfy { $0.host == host.key && !$0.id.isEmpty })
        #expect(Set(worktrees.map(\.id)).count == worktrees.count)
        #expect(
            worktrees.allSatisfy { $0.ready && $0.said == nil },
            "a folder's worktree isn't ready"
        )
    }

    @Test func everyErrorReads() throws {
        let data = try Fixtures.data("errors.json")
        let outcomes = try JSONDecoder().decode([Outcome].self, from: data)
        let failures = outcomes.compactMap { outcome -> PhoneFailure? in
            if case .failure(let failure) = outcome.result { return failure }
            return nil
        }
        #expect(failures.count == outcomes.count)
        #expect(failures.allSatisfy { !$0.says.isEmpty })
        #expect(failures[2].says == "That code didn't work.")
        let errors = failures.map(\.error)
        guard case .code = errors[0] else {
            Issue.record("not a code: \(errors[0])")
            return
        }
        guard case .unreachable(let address, _) = errors[1] else {
            Issue.record("reached: \(errors[1])")
            return
        }
        #expect(address == "127.0.0.1:1")
        guard case .refused(let refusal) = errors[2] else {
            Issue.record("not refused: \(errors[2])")
            return
        }
        #expect(refusal.code == .codeRefused && !refusal.retryable)
        let codes = errors.compactMap { error -> PoolErrorCode? in
            if case .refused(let refusal) = error { refusal.code } else { nil }
        }
        let found = DeviceKey(hex: String(repeating: "08", count: 32))
        #expect(codes.contains(.notInPool))
        #expect(codes.contains(.unknownDevice))
        #expect(codes.contains(.wrongKey(found: found)))
        #expect(errors.contains(.badProof))
        #expect(errors.contains(.notAttached("term_not_attached")))
        #expect(errors.contains(.noKey("no-such-key")))
        #expect(errors.contains(.noAnswer))
        #expect(errors.contains(.noMac(host)))
        #expect(errors.contains { if case .service(.app, _) = $0 { true } else { false } })
        let refused = errors.compactMap { if case .app(let refusal) = $0 { refusal } else { nil } }
        #expect(refused.map(\.code) == ["chat_at_work"])
        #expect(refused.first?.chats == ["Fix the login"])
        #expect(
            errors.contains(
                .service(
                    .workspace,
                    detail: "main has no .koyo/ environment. An agent can set one up."
                )
            )
        )
    }
}
