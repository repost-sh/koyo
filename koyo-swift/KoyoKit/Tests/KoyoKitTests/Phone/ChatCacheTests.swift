import Foundation
import KoyoWire
import Testing

@testable import KoyoPhone

@MainActor
@Suite struct ChatCacheTests {
    private let host = DeviceKey(
        hex: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
    )

    private func summary(_ id: String, tabOpen: Bool = true, updatedAt: String) -> ThreadSummary {
        ThreadSummary(
            id: id,
            cwd: "/src/app",
            title: "Chat \(id)",
            provider: .claude,
            status: .idle,
            unread: false,
            tabOpen: tabOpen,
            updatedAt: updatedAt
        )
    }

    private func makePhone() -> Phone {
        Phone(
            folder: URL(fileURLWithPath: "/tmp/koyo-chat-cache-tests"),
            name: "Test",
            release: "0.1.0",
            commit: "0000000",
            clock: ContinuousClock()
        )
    }

    @Test func candidatesOrderNewestOpenChatsAndSkipAlreadyFollowedOrFresh() {
        let phone = makePhone()
        let cache = ChatCache()
        let closed = summary("closed", tabOpen: false, updatedAt: "2026-12-17T19:00:00Z")
        let oldest = summary("old", updatedAt: "2026-12-17T10:00:00Z")
        let newest = summary("new", updatedAt: "2026-12-17T18:00:00Z")
        let followed = summary("live", updatedAt: "2026-12-17T18:30:00Z")

        let liveSession = ChatSession(phone: phone, key: ChatKey(host: host, thread: "live"))
        liveSession.open()
        let sessions: [ChatKey: ChatSession] = [liveSession.key: liveSession]

        let targets = cache.candidates(
            in: [host: [oldest, closed, followed, newest]],
            on: [host]
        ) { sessions[$0] }

        #expect(targets.map(\ChatCache.Target.key.thread) == ["new", "old"])
    }

    @Test func pruneDropsClosedChatsFromRetention() {
        let phone = makePhone()
        let cache = ChatCache()
        weak var dropped: ChatSession?
        do {
            let session = ChatSession(phone: phone, key: ChatKey(host: host, thread: "gone"))
            cache.retain(session)
            dropped = session
        }
        #expect(dropped != nil)
        cache.prune(on: host, keeping: ["kept"])
        #expect(dropped == nil)
    }
}
