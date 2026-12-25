import SwiftUI
import Testing
import UIKit

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// Long chats render visible content at the bottom on cold open and keep new follow-up messages
/// and streamed answers visible without overshooting or culling rows to a blank viewport.
extension ScreenTests {
    @Test(.timeLimit(.minutes(1)))
    func longChatColdOpenAndFollowUpStayVisible() async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let base = try Given.threadUpdate("update-thread-said")
        let initial = try longThread(from: base.view, turns: 16, liveAnswer: nil)
        let session = phone.chat(ChatKey(host: host, thread: initial.id))
        let tab = ChatTab(phone: phone, session: session)
        let page = ChatPage(
            tab: tab,
            insets: EdgeInsets(top: 104, leading: 0, bottom: 0, trailing: 0)
        )
        .environment(phone)

        try await Screen.host(page, look: .dark) { window in
            try await Task.sleep(for: .milliseconds(100))
            phone.take(.update(.thread(host: host, view: initial)))
            try await Task.sleep(for: .milliseconds(300))

            let openPixels = try Self.brightBodyPixels(in: window)
            #expect(openPixels > 400, "cold open of long chat rendered blank (\(openPixels) px)")

            let followUp = try longThread(
                from: base.view,
                turns: 17,
                liveAnswer: "Checking the deployment status now."
            )
            phone.take(.update(.thread(host: host, view: followUp)))
            try await Task.sleep(for: .milliseconds(150))
            if let lastItem = followUp.items.last {
                phone.take(
                    .update(
                        .threadAppended(
                            Appended(
                                host: host,
                                thread: followUp.id,
                                item: lastItem.id,
                                text: " All services are healthy and live in production."
                            )
                        )
                    )
                )
            }
            try await Task.sleep(for: .milliseconds(300))

            let followUpPixels = try Self.brightBodyPixels(in: window)
            #expect(
                followUpPixels > 400,
                "follow-up message and streaming answer rendered blank (\(followUpPixels) px)"
            )
        }
    }

    /// A message the person sent, long enough to be cut: its link, its code and Show More read on the
    /// accent its bubble is filled with.
    @Test func chatSaid() async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let base = try Given.threadUpdate("update-thread-said")
        let said = """
            The two PDFs are built, **ready to sign**, at `signedFilePath(address, file)` on \
            http://koyo.localhost:4321, as [the plan](https://koyo.dev/plan) says.

            - [x] The agreement
            - [ ] The order form

            > Nothing is committed yet.

            Send the first envelope from a deal once the checks pass, then tell me what came back.
            """
        let view = try longThread(from: base.view, turns: 1, liveAnswer: nil, prompt: said)
        let session = phone.chat(ChatKey(host: host, thread: view.id))
        await session.open()?.value
        phone.take(.update(.thread(host: host, view: view)))
        try await Screen.check("chat-said", Self.page(of: session, on: phone))
    }

    /// Counts bright foreground pixels in the visible timeline region between header and composer.
    private static func brightBodyPixels(in window: UIWindow) throws -> Int {
        let image = Screen.drawing(of: window)
        let bytes = try #require(Screen.pixels(of: image))
        let width = Int(image.size.width)
        let height = Int(image.size.height)
        let top = min(height, 140)
        let bottom = max(top, height - 180)
        var bright = 0
        for y in top..<bottom {
            for x in 20..<max(20, width - 20) {
                let at = (y * width + x) * 4
                if bytes[at] > 120 || bytes[at + 1] > 120 || bytes[at + 2] > 120 {
                    bright += 1
                }
            }
        }
        return bright
    }

    /// Builds a synthetic `ThreadView` with `turns` user/assistant pairs using `base`'s thread
    /// metadata, each user's words `prompt` when it's given, so `ChatTimeline` exercises real
    /// multi-page scrolling and optional live streaming.
    private func longThread(
        from base: ThreadView,
        turns: Int,
        liveAnswer: String?,
        prompt: String? = nil
    ) throws -> ThreadView {
        var runs: [[String: Any]] = []
        var items: [[String: Any]] = []
        var rows: [[String: Any]] = []
        for turn in 0..<turns {
            let runID = "run-\(turn)"
            let isLive = liveAnswer != nil && turn == turns - 1
            let promptText =
                prompt ?? "Deploy turn \(turn) to production and report status."
            runs.append([
                "id": runID,
                "status": isLive ? "running" : "completed",
                "prompt": [
                    "text": promptText,
                    "attachments": [] as [[String: Any]],
                ],
                "files": [] as [[String: Any]],
                "usage": ["contextTokens": 48_000, "contextWindow": 200_000],
            ])
            let userIndex = items.count
            let userID = "user-\(turn)"
            items.append([
                "id": userID,
                "runId": runID,
                "status": "completed",
                "kind": "user_message",
                "payload": [
                    "text": promptText,
                    "attachments": [] as [[String: Any]],
                ],
            ])
            rows.append([
                "id": ["item": userID],
                "seq": turn * 3 + 1,
                "kind": ["user": ["item": userIndex, "run": turn]],
                "words": ["line": NSNull(), "lines": [] as [String]],
                "work": [] as [[String: Any]],
            ])
            let answerIndex = items.count
            let answerID = "answer-\(turn)"
            let answerText =
                isLive
                ? (liveAnswer ?? "")
                : "Turn \(turn) is already deploying. The API image is building and the three dashboards are rolling out cleanly."
            items.append([
                "id": answerID,
                "runId": runID,
                "status": isLive ? "running" : "completed",
                "kind": "assistant_text",
                "payload": ["text": answerText, "images": [] as [[String: Any]]] as [String: Any],
            ])
            rows.append([
                "id": ["item": answerID],
                "seq": turn * 3 + 2,
                "kind": ["answer": ["item": answerIndex, "run": turn, "last": true]],
                "words": ["line": NSNull(), "lines": [] as [String]],
                "work": [] as [[String: Any]],
            ])
        }
        let thread: [String: Any] = [
            "id": base.thread.id,
            "provider": base.thread.provider.id,
            "cwd": base.thread.cwd,
            "title": base.thread.title,
            "fast": false,
            "tabOpen": true,
        ]
        let payload: [String: Any] = [
            "id": base.id,
            "thread": thread,
            "work": ["turn": false, "beside": ["subagents": 0, "tasks": 0]] as [String: Any],
            "info": ["subagents": [] as [[String: Any]]] as [String: Any],
            "runs": runs,
            "items": items,
            "requests": [] as [[String: Any]],
            "rows": rows,
        ]
        let data = try JSONSerialization.data(withJSONObject: payload)
        return try JSONDecoder().decode(ThreadView.self, from: data)
    }
}
