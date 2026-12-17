import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// The tabs the phone keeps of sessions no Mac lays out: a session opened beside another stands
/// right after it, and a session beside none is alone.
struct OwnTabsTests {
    private let chat = SessionID.chat(ChatKey(host: Self.host, thread: "chat"))
    private let first = SessionID.terminal(TerminalKey(host: Self.host, terminal: "first"))
    private let second = SessionID.terminal(TerminalKey(host: Self.host, terminal: "second"))
    private static let host = DeviceKey(hex: String(repeating: "01", count: 32))

    @Test func aSessionOpenedBesideAnotherStandsRightAfterIt() {
        var tabs = OwnTabs()
        #expect(tabs.tab(of: chat).panes.map(\.session) == [chat])
        _ = tabs.add(first, beside: chat)
        let added = tabs.add(second, beside: chat)
        let tab = tabs.tab(of: chat)
        #expect(tab.panes.map(\.session) == [chat, second, first])
        #expect(tabs.tab(of: first) == tab, "the sessions of a tab have different ones")
        #expect(Set(tab.panes.map(\.id)).count == 3)
        #expect(added == tab.panes[1].id)
    }
}
