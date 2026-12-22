import Foundation
import Testing

@testable import KoyoPhone
@testable import KoyoWire

/// The phone's model takes in the home the core hands it: each host's sessions in none of its
/// worktrees as openable as the rest; what's kept of a host's sessions pruned only by what the
/// home heard of them, and all of it of a host the home no longer knows.
@MainActor
struct PhoneHomeTests {
    private let phone = Phone(
        folder: URL.temporaryDirectory.appending(
            path: UUID().uuidString,
            directoryHint: .isDirectory
        ),
        name: "iPhone",
        release: "0.1.0",
        commit: String(repeating: "0", count: 40),
        clock: SteppedClock()
    )

    @Test func aSessionInNoWorktreeStaysOpenableAndAHostTheHomeNoLongerKnowsTakesItsScreens()
        throws
    {
        let frame = try Fixtures.screen("frame-echo")
        let record = TerminalRecord(
            status: .prompt,
            statusReason: "prompt",
            handle: frame.terminal,
            cwd: "/elsewhere"
        )
        let loose = Session.terminal(
            host: frame.host,
            TerminalSummary(record: record, title: "zsh")
        )
        let known = HomeHost(
            key: frame.host,
            chatsHeard: true,
            terminalsHeard: true,
            loose: [loose]
        )
        phone.take(.update(.home(Home(spaces: [], hosts: [known]))))
        #expect(phone.listedTerminal(frame.key)?.record == record, "a terminal in no worktree")
        phone.take(.frames([frame]))
        #expect(phone.screens[frame.key] == frame)
        phone.take(.update(.home(Home(spaces: [], hosts: []))))
        #expect(phone.screens[frame.key] == nil, "a host the home no longer knows kept its screen")
    }

    @Test func whatsKeptOfAHostsChatsIsPrunedOnlyByWhatTheHomeHeardOfThem() throws {
        let mac = DeviceKey(hex: String(repeating: "07", count: 32))
        let gone = DeviceKey(hex: String(repeating: "08", count: 32))
        let chat = ThreadSummary(
            id: "thread-1",
            cwd: "/w/koyo",
            title: "Fix the login",
            provider: .claude,
            unread: false,
            tabOpen: true,
            activity: Activity()
        )
        let host = { (key: DeviceKey, heard: Bool, loose: [Session]) in
            HomeHost(key: key, chatsHeard: heard, terminalsHeard: heard, loose: loose)
        }
        let before = HomeSessions(
            Home(
                spaces: [],
                hosts: [host(mac, true, [.chat(host: mac, chat)]), host(gone, true, [])]
            )
        )
        let unheard = HomeSessions(Home(spaces: [], hosts: [host(mac, false, [])]))
        #expect(unheard.chatsKept(after: before) == [gone: []], "the Mac's chats weren't heard")
        #expect(unheard.terminalsKept(after: before) == [gone: []])
        let heard = HomeSessions(Home(spaces: [], hosts: [host(mac, true, [])]))
        #expect(heard.chatsKept(after: before) == [mac: [], gone: []], "the Mac said it has none")
        let shown = ChatKey(host: mac, thread: chat.id)
        #expect(before.chatsKept(after: unheard) == [mac: [shown], gone: []], "newly heard")
        #expect(before.chatsKept(after: before).isEmpty, "the same chats as before")
    }
}
