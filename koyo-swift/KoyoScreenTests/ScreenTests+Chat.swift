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
        let initial = try Self.thread(from: base.view, saying: Self.deploys(16))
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

            let followUp = try Self.thread(
                from: base.view,
                saying: Self.deploys(16) + [
                    Exchange(
                        said: ["Deploy turn 16 to production and report status."],
                        answers: ["Checking the deployment status now."]
                    )
                ],
                live: true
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
}
