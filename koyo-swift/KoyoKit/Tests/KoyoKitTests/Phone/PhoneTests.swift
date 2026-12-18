import Foundation
import KoyoPhoneCore
import Observation
import Testing
import os

@testable import KoyoPhone
@testable import KoyoWire

/// The phone's model takes in what the core hands it: its state, the pool's projects, a host's
/// lists, an open chat's changes and a terminal's screens, each to whoever shows it.
@MainActor
struct PhoneTests {
    private let folder = URL.temporaryDirectory.appending(
        path: UUID().uuidString,
        directoryHint: .isDirectory
    )
    private let phone: Phone
    /// The clock the phone's drafts wait on, which only the tests move.
    private let clock = SteppedClock()
    /// The commit the tests' phones say they were built from.
    private static let commit = String(repeating: "0", count: 40)

    init() {
        phone = Phone(
            folder: folder,
            name: "iPhone",
            release: "0.1.0",
            commit: Self.commit,
            clock: clock
        )
    }

    /// The phone started again on the tests' folder, as after a restart, its drafts waiting on
    /// the tests' clock.
    private func restarted() -> Phone {
        Phone(folder: folder, name: "iPhone", release: "0.1.0", commit: Self.commit, clock: clock)
    }

    @Test func aMembersHostsAreTheDevicesThatListenAndThisPhoneIsListedFirst() throws {
        let every = try Fixtures.decode(Update.self, "state-every.json")
        phone.take(.update(every))
        #expect(
            phone.devices.map(\.name) == [
                "iPhone", "buildbox", "buildbox-2", "iPad", "koyo-air", "koyo-macbook",
                "koyo-studio",
            ]
        )
        #expect(
            phone.hosts.map(\.name) == [
                "buildbox", "buildbox-2", "koyo-air", "koyo-macbook", "koyo-studio",
            ]
        )
        phone.take(.update(.state(.alone)))
        #expect(phone.devices.isEmpty && phone.hosts.isEmpty)
    }

    @Test func aHostThatCantBeReachedKeepsItsWorktrees() throws {
        let update = try Fixtures.decode(Update.self, "update-projects.json")
        guard case .projects(let listed) = update else {
            Issue.record("not the projects' update")
            return
        }
        phone.take(.update(try Fixtures.decode(Update.self, "state-member.json")))
        phone.take(.update(update))
        #expect(!listed.flatMap(\.worktrees).isEmpty)
        phone.take(.update(try Fixtures.decode(Update.self, "state-offline.json")))
        #expect(phone.projects == listed)
        #expect(listed.flatMap(\.worktrees).allSatisfy { phone.device($0.host)?.state == .offline })
        let shown = try #require(listed.first)
        #expect(phone.project(shown.key) == shown)
    }

    @Test func aChatIsOneSessionWhereverItShowsShownEachChangeOnceFollowed() throws {
        let update = try Fixtures.decode(Update.self, "update-thread-said.json")
        guard case .thread(let host, let view) = update else {
            Issue.record("not a thread update")
            return
        }
        let key = ChatKey(host: host, thread: view.id)
        let chat = phone.chat(key)
        #expect(phone.chat(key) === chat)
        phone.take(.update(update))
        #expect(chat.rows.isEmpty && chat.thread == nil)
        chat.open()
        phone.take(.update(update))
        #expect(chat.rows.map(\.row) == view.rows)
        #expect(chat.thread == view.thread && chat.isWorking == view.isWorking)
    }

    /// A message sent while a turn worked is the chat's last row, what it will say, and once a
    /// stop held the queue the chat says it waits for a person, in the core's words; a chat
    /// whose queue goes on by itself says nothing of it.
    @Test func aStoppedChatHoldsTheMessageThatWaitedAtItsEnd() throws {
        let held = try Fixtures.decode(Update.self, "update-thread-held.json")
        guard case .thread(let host, let view) = held else {
            Issue.record("not a thread update")
            return
        }
        let chat = phone.chat(ChatKey(host: host, thread: view.id))
        chat.open()
        phone.take(.update(held))
        let waiting = try #require(view.runs.last)
        #expect(chat.heldQueue == "1 queued message is waiting")
        #expect(chat.rows.last?.shows == .queued(waiting))
        phone.take(.update(try Fixtures.decode(Update.self, "update-thread-said.json")))
        #expect(chat.heldQueue == nil)
    }

    /// A waiting message that goes while it's being changed is changed no more, and what it was
    /// being changed to say comes after what's written in the chat's draft, which is kept.
    @Test func aMessageThatGoesWhileItsChangedLeavesItsNewWordsInTheDraft() throws {
        let held = try Fixtures.decode(Update.self, "update-thread-held.json")
        guard case .thread(let host, let view) = held else {
            Issue.record("not a thread update")
            return
        }
        let chat = phone.chat(ChatKey(host: host, thread: view.id))
        chat.open()
        phone.take(.update(held))
        chat.draft.text = "Half a thought"
        chat.edit(queued: try #require(view.runs.last))
        chat.write(queued: "And the docs?")
        phone.take(.update(held))
        #expect(chat.queuedEdit?.text == "And the docs?" && chat.draft.text == "Half a thought")
        phone.take(.update(try Fixtures.decode(Update.self, "update-thread-said.json")))
        #expect(chat.queuedEdit == nil)
        #expect(chat.draft.text == "Half a thought\n\nAnd the docs?")
        #expect(phone.draft(for: chat.key) == chat.draft)
    }

    /// Text streaming into an answer changes the answer's row and nothing else a screen reads of
    /// the chat: not which rows it has, its record, whether it works, nor any other row; and the
    /// chat whole again keeps every row it had.
    @Test func textStreamingIntoAnAnswerChangesItsRowAlone() throws {
        let update = try Fixtures.decode(Update.self, "update-thread-said.json")
        guard case .thread(let host, let view) = update,
            case .threadAppended(let grown) = try Fixtures.decode(
                Update.self,
                "update-thread-appended.json"
            )
        else {
            Issue.record("the chat's updates didn't read")
            return
        }
        let chat = phone.chat(ChatKey(host: host, thread: view.id))
        chat.open()
        phone.take(.update(update))
        let rows = chat.rows
        let answer = try #require(rows.last)
        let changed = OSAllocatedUnfairLock<[String]>(initialState: [])
        withObservationTracking {
            _ = (chat.rows, chat.thread, chat.isWorking, chat.info, chat.catalog)
        } onChange: {
            changed.withLock { $0.append("the chat") }
        }
        let answered = answer.id
        for row in rows {
            withObservationTracking {
                _ = (row.row, row.shows)
            } onChange: { [id = row.id] in
                changed.withLock { $0.append(id == answered ? "the answer" : "\(id)") }
            }
        }
        phone.take(.update(.threadAppended(grown)))
        #expect(changed.withLock { $0 } == ["the answer"])
        guard case .answer(let item) = answer.shows, case .assistantText(let text) = item.body
        else {
            Issue.record("the last row isn't the answer: \(answer.shows)")
            return
        }
        #expect(text == "You said: Is it on?" + grown.text)
        phone.take(.update(update))
        let keptRows = chat.rows.elementsEqual(rows, by: ===)
        #expect(keptRows)
        #expect(answer.shows == RowShows(try #require(view.rows.last), in: view))
    }

    /// Text streaming into a chat's items reaches the main queue gathered, one delivery for all
    /// that grew before the queue took it, and never ahead of an update that came before it nor
    /// behind one that came after.
    @Test func streamedTextIsGatheredInOrderWithTheOtherUpdates() async throws {
        let streamed = try Fixtures.data("update-thread-appended.json")
        let whole = try Fixtures.data("update-thread-said.json")
        guard
            case .threadAppended(let grown) = try Fixtures.decode(
                Update.self,
                "update-thread-appended.json"
            ),
            case .thread = try Fixtures.decode(Update.self, "update-thread-said.json")
        else {
            Issue.record("the chat's updates didn't read")
            return
        }
        let delivered = OSAllocatedUnfairLock<[String]>(initialState: [])
        let feed = Feed { delivery in
            let said: String =
                switch delivery {
                case .update(.threadAppended(let grown)): "grown by \(grown.text)"
                case .thread, .update(.thread): "whole"
                case .update, .frames: "other"
                }
            delivered.withLock { $0.append(said) }
        }
        for bytes in [streamed, streamed, whole, streamed] {
            bytes.withUnsafeBytes { feed.take(kind: UInt32(KOYO_PHONE_UPDATE_JSON), bytes: $0) }
        }
        await withCheckedContinuation { taken in DispatchQueue.main.async { taken.resume() } }
        #expect(
            delivered.withLock { $0 } == [
                "grown by \(grown.text + grown.text)", "whole", "grown by \(grown.text)",
            ]
        )
    }

    @Test func aTerminalsScreensGoToTheSessionItsViewLaidOut() throws {
        let frame = try Fixtures.screen("frame-echo")
        let session = TerminalSession(phone: phone, host: frame.host, terminal: frame.terminal)
        let made = TerminalSession(phone: phone, host: frame.host, terminal: frame.terminal)
        var drawn: [TerminalFrame] = []
        session.shown = { drawn.append($0) }
        session.layOut(Grid(cols: 40, rows: 12, cellWidthPx: 24, cellHeightPx: 51))
        phone.take(.frames([frame]))
        #expect(session.frame == frame && drawn == [frame])
        #expect(session.background == frame.background)
        #expect(made.frame == nil && made.background == nil)
        let resumed = TerminalSession(
            phone: phone,
            host: frame.host,
            terminal: frame.terminal,
            showing: frame
        )
        #expect(resumed.background == frame.background)
    }

    @Test func aTerminalsNewScreenChangesWhatReadsItsOwnAndNoOther() throws {
        let frames = try Fixtures.frames("frame-echo")
        let first = try TerminalFrame(packed: try #require(frames.first))
        let last = try Fixtures.screen("frame-echo")
        try #require(first != last)
        let other = TerminalKey(host: first.host, terminal: "term_other")
        phone.take(.frames([first]))
        let told = OSAllocatedUnfairLock(initialState: (other: false, own: false))
        withObservationTracking {
            _ = phone.screens[other]
        } onChange: {
            told.withLock { $0.other = true }
        }
        withObservationTracking {
            _ = phone.screens[first.key]
        } onChange: {
            told.withLock { $0.own = true }
        }
        phone.take(.frames([last]))
        #expect(phone.screens[first.key] == last)
        #expect(told.withLock { $0 } == (other: false, own: true))
    }

    @Test func aHostsListsFollowWhatTheCoreSays() throws {
        let projects = try Fixtures.decode(Update.self, "update-projects.json")
        let threads = try Fixtures.decode(Update.self, "update-threads.json")
        let terminals = try Fixtures.decode(Update.self, "update-terminals.json")
        guard case .projects(let added) = projects, case .threads(let host, let listed) = threads,
            case .terminals(_, let shown) = terminals
        else {
            Issue.record("the lists' updates didn't read: \(projects), \(threads), \(terminals)")
            return
        }
        phone.take(.update(projects))
        phone.take(.update(threads))
        phone.take(.update(terminals))
        #expect(phone.projects == added)
        #expect(added.map(\.name) == ["koyo", "site"])
        #expect(phone.threads[host] == listed)
        #expect(!listed.isEmpty && listed.allSatisfy { !$0.tabOpen })
        #expect(phone.terminalLists[host] == shown)
    }

    @Test func aTerminalsLinkAndItsClosingReachItsScreen() throws {
        let down = try Fixtures.decode(Update.self, "update-terminal-down.json")
        let up = try Fixtures.decode(Update.self, "update-terminal-up.json")
        guard case .terminalLink(let host, let terminal, false) = down,
            case .terminalLink(_, _, true) = up
        else {
            Issue.record("the terminal's link updates didn't read: \(down), \(up)")
            return
        }
        let session = TerminalSession(phone: phone, host: host, terminal: terminal)
        session.layOut(Grid(cols: 40, rows: 12, cellWidthPx: 24, cellHeightPx: 51))
        phone.take(.update(down))
        #expect(!session.linked)
        session.failure = PhoneFailure(.noAnswer, says: "no answer")
        phone.take(.update(up))
        #expect(session.linked && session.failure == nil && !session.ended)
        phone.take(.update(.terminalClosed(host: host, terminal: terminal)))
        #expect(session.ended)
        guard case .terminalClosed = try Fixtures.decode(Update.self, "update-terminal-closed.json")
        else {
            Issue.record("the terminal closed update didn't read")
            return
        }
    }

    @Test func aChatsDraftIsKeptForItThroughARestart() async {
        let chat = ChatKey(
            host: DeviceKey(hex: String(repeating: "07", count: 32)),
            thread: "thread-1"
        )
        let draft = Draft(
            text: "half a thought",
            photos: [FileToSend(path: "/tmp/photo.jpg", name: "photo-1.jpg", mime: "image/jpeg")]
        )
        let kept = phone.keep(draft, for: chat)
        clock.advance(by: Phone.draftPause)
        await kept?.value
        let again = restarted()
        #expect(again.draft(for: chat) == draft)
        let emptied = again.keep(Draft(), for: chat)
        clock.advance(by: Phone.draftPause)
        await emptied?.value
        #expect(restarted().draft(for: chat) == Draft())
    }

    /// What's typed reaches the folder once the typing pauses, not at every key, and at once as
    /// the drafts are written when the app leaves the screen or a composer goes.
    @Test func aDraftReachesTheFolderOnceTheTypingPauses() async {
        let chat = ChatKey(
            host: DeviceKey(hex: String(repeating: "07", count: 32)),
            thread: "thread-1"
        )
        let kept = { self.restarted().draft(for: chat) }
        let half = phone.keep(Draft(text: "half"), for: chat)
        clock.advance(by: Phone.draftPause / 2)
        let thought = phone.keep(Draft(text: "half a thought"), for: chat)
        await half?.value
        #expect(kept() == Draft())
        clock.advance(by: Phone.draftPause / 2)
        #expect(kept() == Draft())
        clock.advance(by: Phone.draftPause / 2)
        await thought?.value
        #expect(kept() == Draft(text: "half a thought"))
        phone.keep(Draft(text: "a whole thought"), for: chat)
        await phone.writeDrafts()?.value
        #expect(kept() == Draft(text: "a whole thought"))
    }

    @Test func askingWithNoCoreRunningComesToNothingAScreenShows() async {
        #expect(await phone.ask(.join(code: "KOYO:100.101.102.103:6278/48219937")) == nil)
    }

    @Test func aDeviceThatJoinsIsSaidOnceAndNeverInTheFirstState() throws {
        let member = try Fixtures.decode(Update.self, "state-member.json")
        let joined = try Fixtures.decode(Update.self, "state-reconnecting.json")
        phone.take(.update(joined))
        #expect(phone.arrival == nil)
        phone.take(.update(.state(.alone)))
        phone.take(.update(member))
        #expect(phone.arrival == nil)
        phone.take(.update(joined))
        #expect(phone.arrival?.name == "iPhone")
        guard case .state(let state) = joined, let listing = PoolListing(state) else {
            Issue.record("not a member")
            return
        }
        #expect(listing.joined(since: listing).isEmpty)
    }

    @Test func thePoolThisPhoneJoinsSaysNoOneJoinedAndDevicesThatJoinItAfterAreSaidOneAtATime()
        throws
    {
        guard
            case .state(.member(let first, let joins)) = try Fixtures.decode(
                Update.self,
                "state-member.json"
            ),
            case .state(.member(let every, _)) = try Fixtures.decode(
                Update.self,
                "state-every.json"
            )
        else {
            Issue.record("not a member")
            return
        }
        phone.take(.update(.state(.member(devices: first, joins: joins))))
        let joined = joins &+ 1
        phone.take(.update(.state(.member(devices: Array(every.prefix(4)), joins: joined))))
        #expect(phone.arrival == nil, "the pool this phone joined was said to join it")
        phone.take(.update(.state(.member(devices: Array(every.prefix(6)), joins: joined))))
        #expect(phone.arrival?.name == every[4].name)
        #expect(phone.arrivals == Array(every[4...5]))
    }

    /// While a screen transition holds updates, streaming terminal frames, chat deltas, and host
    /// list updates wait without triggering observations, and flush once every hold releases.
    @Test func transitionHoldFreezesStreamingUpdatesUntilReleased() throws {
        let threadUpdate = try Fixtures.decode(Update.self, "update-thread-said.json")
        guard case .thread(let host, let view) = threadUpdate,
            case .threadAppended(let grown) = try Fixtures.decode(
                Update.self,
                "update-thread-appended.json"
            ),
            case .threads(_, let listedThreads) = try Fixtures.decode(
                Update.self,
                "update-threads.json"
            )
        else {
            Issue.record("chat fixtures didn't read")
            return
        }
        let frame = try Fixtures.screen("frame-echo")
        let chat = phone.chat(ChatKey(host: host, thread: view.id))
        chat.open()
        phone.take(.update(threadUpdate))
        let answer = try #require(chat.rows.last)
        let terminal = TerminalSession(phone: phone, host: frame.host, terminal: frame.terminal)
        var drawn: [TerminalFrame] = []
        terminal.shown = { drawn.append($0) }
        terminal.layOut(Grid(cols: 40, rows: 12, cellWidthPx: 24, cellHeightPx: 51))
        phone.holdCards()
        phone.holdCards()
        let invalidated = OSAllocatedUnfairLock(initialState: false)
        withObservationTracking {
            _ = (answer.shows, phone.threads[host], phone.screens[frame.key])
        } onChange: {
            invalidated.withLock { $0 = true }
        }
        phone.take(.frames([frame]))
        phone.take(.update(.threadAppended(grown)))
        phone.take(.update(.threadAppended(grown)))
        phone.take(.update(.threads(host: host, threads: listedThreads)))
        #expect(!invalidated.withLock { $0 })
        #expect(drawn.isEmpty)
        phone.letCardsGo()
        #expect(drawn.isEmpty && phone.screens[frame.key] == nil)
        phone.letCardsGo()
        #expect(drawn == [frame] && phone.screens[frame.key] == frame)
        #expect(phone.threads[host] == listedThreads)
        if case .answer(let item) = answer.shows, case .assistantText(let text) = item.body {
            #expect(text == "You said: Is it on?" + grown.text + grown.text)
        } else {
            Issue.record("expected answer row after release")
        }
    }

    @Test func retainWatchOnlyIncrementsAnActiveOverviewWatch() {
        let key = TerminalKey(
            host: DeviceKey(hex: String(repeating: "02", count: 32)),
            terminal: "term-1"
        )
        #expect(!phone.retainWatch(ifWatching: key))
        phone.watch(key)
        #expect(phone.retainWatch(ifWatching: key))
        phone.unwatch(key)
        #expect(phone.retainWatch(ifWatching: key))
        phone.unwatch(key)
        phone.unwatch(key)
        #expect(!phone.retainWatch(ifWatching: key))
    }

    @Test func terminalEngagementDefersAttachCancelsPendingResizeAndFlushesOfflineLead() async {
        let host = DeviceKey(hex: String(repeating: "02", count: 32))
        let session = TerminalSession(phone: phone, host: host, terminal: "term-focus")
        let initial = Grid(cols: 40, rows: 12, cellWidthPx: 24, cellHeightPx: 51)
        let wider = Grid(cols: 50, rows: 16, cellWidthPx: 24, cellHeightPx: 51)
        let tallest = Grid(cols: 50, rows: 24, cellWidthPx: 24, cellHeightPx: 51)

        session.setEngagement(.background)
        session.layOut(initial)
        #expect(session.measured == initial && session.grid == nil)

        session.setEngagement(.focused)
        #expect(session.grid == initial && session.pendingGrid == nil)

        let queued = session.layOut(wider)
        #expect(session.grid == initial && session.pendingGrid == wider)

        session.setEngagement(.background)
        clock.advance(by: TerminalSession.resizeDebounce)
        await queued?.value
        #expect(session.grid == initial && session.pendingGrid == nil)

        session.layOut(tallest)
        #expect(session.grid == initial && session.measured == tallest)

        session.link(false)
        session.setEngagement(.focused)
        #expect(session.grid == tallest && session.pendingLead)

        session.setEngagement(.background)
        #expect(!session.pendingLead)

        session.setEngagement(.focused)
        #expect(session.pendingLead)
        session.link(true)
        #expect(!session.pendingLead)

        session.setEngagement(.inactive)
        #expect(session.grid == nil)
    }
}
