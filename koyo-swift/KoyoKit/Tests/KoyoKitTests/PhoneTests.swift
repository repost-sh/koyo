import Foundation
import Testing

@testable import KoyoKit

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

    @Test func aHostThatCantBeReachedKeepsItsWorktreesEachRowSayingSo() throws {
        let update = try Fixtures.decode(Update.self, "update-projects.json")
        guard case .projects(let listed) = update else {
            Issue.record("not the projects' update")
            return
        }
        phone.take(.update(try Fixtures.decode(Update.self, "state-member.json")))
        phone.take(.update(update))
        let rows = { listed.flatMap(\.worktrees).map { Words.onRow(self.phone.device($0.host)) } }
        #expect(!rows().isEmpty && rows().allSatisfy { $0 == "koyo-macbook" })
        phone.take(.update(try Fixtures.decode(Update.self, "state-offline.json")))
        #expect(phone.projects == listed)
        #expect(rows().allSatisfy { $0 == "koyo-macbook · Offline" })
        let shown = try #require(listed.first)
        #expect(phone.project(shown.key) == shown)
    }

    @Test func anOpenChatIsShownEachChangeAndOneNotOpenedIsNot() async throws {
        let update = try Fixtures.decode(Update.self, "update-thread-said.json")
        guard case .thread(let host, let view) = update else {
            Issue.record("not a thread update")
            return
        }
        let open = ChatSession(phone: phone, host: host, thread: view.id)
        let made = ChatSession(phone: phone, host: host, thread: view.id)
        await open.open()
        phone.take(.update(update))
        #expect(open.view == view)
        #expect(made.view == nil)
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
        #expect(made.frame == nil)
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
        var told: [Bool] = []
        var ended = false
        session.linkChanged = { told.append($0) }
        session.ended = { ended = true }
        session.layOut(Grid(cols: 40, rows: 12, cellWidthPx: 24, cellHeightPx: 51))
        phone.take(.update(down))
        #expect(!session.linked)
        phone.take(.update(up))
        #expect(session.linked && told == [false, true])
        phone.take(.update(.terminalClosed(host: host, terminal: terminal)))
        #expect(ended)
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

    @Test func whatAHostSaysBesideItsNameAndOnItsWorktreesRowsAndWhatAFailedJoinSays() throws {
        guard
            case .state(.member(let devices, _)) = try Fixtures.decode(
                Update.self,
                "state-every.json"
            )
        else {
            Issue.record("not a member")
            return
        }
        #expect(
            devices.map(Words.beside) == [
                nil, nil, "Offline", "Needs Koyo 1.9.0 or later", "Needs Koyo 2.0.0 or later", nil,
                "Reconnecting",
                "Set up again",
            ]
        )
        let host = try #require(devices.first { $0.state == .connected })
        #expect(Words.onRow(host) == host.name)
        #expect(
            devices.filter { Words.beside($0) != nil }.map { Words.onRow($0) } == [
                "koyo-studio · Offline", "buildbox · Needs Koyo 1.9.0 or later",
                "koyo-mini · Needs Koyo 2.0.0 or later",
                "buildbox-2 · Reconnecting", "koyo-air · Set up again",
            ]
        )
        #expect(Words.onRow(nil) == "Offline")
        let failures = try JSONDecoder().decode([Outcome].self, from: Fixtures.data("errors.json"))
            .compactMap {
                if case .failure(let failure) = $0.result { failure } else { nil }
            }
        #expect(JoinMessage(failures[0]).text == "That code didn't work.")
        #expect(
            JoinMessage(failures[1]).text
                == "Can't reach 127.0.0.1:1. Check that Tailscale is connected."
        )
        #expect(JoinMessage(failures[2]).text == "That code didn't work.")
        let other = try #require(failures.first { $0.error == .badProof })
        #expect(JoinMessage(other) == .codeRefused)
        #expect(
            Set(failures.map { JoinMessage($0).text }).isSubset(of: [
                "That code didn't work.",
                "Can't reach 127.0.0.1:1. Check that Tailscale is connected.",
                "Needs Koyo 1.9.0 or later",
            ])
        )
    }

    @Test func aHostSetUpAgainIsSaidSoAndNotThatTailscaleIsOff() throws {
        guard
            case .state(.member(let devices, _)) = try Fixtures.decode(
                Update.self,
                "state-every.json"
            )
        else {
            Issue.record("not a member")
            return
        }
        let again = try #require(devices.first { $0.state == .setUpAgain })
        let offline = try #require(devices.first { $0.state == .offline })
        let said = "koyo-air was set up again. Scan its code to add it."
        #expect(Words.unreached(again) == said)
        #expect(
            Words.unreached(offline)
                == "Can't reach koyo-studio. Check that Tailscale is connected."
        )
        let failures = try JSONDecoder().decode([Outcome].self, from: Fixtures.data("errors.json"))
            .compactMap {
                if case .failure(let failure) = $0.result { failure } else { nil }
            }
        let otherKey = try #require(
            failures.first { if case .wrongKey = $0.error { true } else { false } }
        )
        let noHost = try #require(failures.first { $0.error == .noHost })
        #expect(Words.failed(otherKey, host: again) == said)
        #expect(Words.failed(noHost, host: again) == said)
    }

    @Test func removingThisPhoneWithNoHostToTellSaysTheHostsKeepListingIt() throws {
        guard
            case .state(.member(let connected, _)) = try Fixtures.decode(
                Update.self,
                "state-member.json"
            ),
            case .state(.member(let offline, _)) = try Fixtures.decode(
                Update.self,
                "state-offline.json"
            )
        else {
            Issue.record("not a member")
            return
        }
        let me = try #require(offline.first { $0.state == .thisDevice })
        let host = try #require(offline.first { $0.state == .offline })
        #expect(
            Words.removing(me, among: offline)
                == "Your computers can't be told, so they'll list this iPhone until you remove it there."
        )
        #expect(Words.removing(me, among: connected) == nil)
        #expect(Words.removing(host, among: offline) == nil)
    }

    @Test func askingWithNoCoreRunningComesToNothingAScreenShows() async {
        #expect(await phone.ask(.join(code: "KOYO:100.101.102.103:6278/48219937")) == nil)
    }

    @Test func aDeviceThatJoinsIsSaidOnceAndNeverInTheFirstState() throws {
        let member = try Fixtures.decode(Update.self, "state-member.json")
        let joined = try Fixtures.decode(Update.self, "state-reconnecting.json")
        phone.take(.update(joined))
        #expect(phone.notice == nil)
        phone.take(.update(.state(.alone)))
        phone.take(.update(member))
        #expect(phone.notice == nil)
        phone.take(.update(joined))
        #expect(phone.notice == "iPhone joined your devices.")
        guard case .state(let state) = joined, let listing = PoolListing(state) else {
            Issue.record("not a member")
            return
        }
        #expect(Words.joined(before: listing, now: listing).isEmpty)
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
        #expect(phone.notice == nil, "the pool this phone joined was said to join it")
        phone.take(.update(.state(.member(devices: Array(every.prefix(6)), joins: joined))))
        #expect(phone.notice == "\(every[4].name) joined your devices.")
        #expect(phone.notices == every[4...5].map { "\($0.name) joined your devices." })
    }
}
