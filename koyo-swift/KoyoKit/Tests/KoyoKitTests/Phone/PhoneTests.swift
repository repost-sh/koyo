import Foundation
import Testing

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

    init() {
        phone = Phone(folder: folder, name: "iPhone", release: "0.1.0")
    }

    @Test func aMembersHostsAreTheDevicesThatListenAndThisPhoneIsListedFirst() throws {
        let every = try Fixtures.decode(Update.self, "state-every.json")
        phone.take(.update(every))
        #expect(
            phone.devices.map(\.name) == [
                "iPhone", "buildbox", "buildbox-2", "iPad", "koyo-air", "koyo-macbook", "koyo-mini",
                "koyo-studio",
            ]
        )
        #expect(
            phone.hosts.map(\.name) == [
                "buildbox", "buildbox-2", "koyo-air", "koyo-macbook", "koyo-mini", "koyo-studio",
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

    @Test func aChatIsOneSessionWhereverItShowsShownEachChangeOnceFollowed() async throws {
        let update = try Fixtures.decode(Update.self, "update-thread-said.json")
        guard case .thread(let host, let view) = update else {
            Issue.record("not a thread update")
            return
        }
        let key = ChatKey(host: host, thread: view.id)
        let chat = phone.chat(key)
        #expect(phone.chat(key) === chat)
        phone.take(.update(update))
        #expect(chat.view == nil)
        await chat.open()
        phone.take(.update(update))
        #expect(chat.view == view)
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
        await phone.keep(draft, for: chat)?.value
        let again = Phone(folder: folder, name: "iPhone", release: "0.1.0")
        #expect(again.draft(for: chat) == draft)
        await again.keep(Draft(), for: chat)?.value
        #expect(Phone(folder: folder, name: "iPhone", release: "0.1.0").draft(for: chat) == Draft())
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
}
