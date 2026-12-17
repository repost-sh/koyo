import SwiftUI
import Testing
import UIKit

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// A tab's info: how it looks, and its place after every tab's panes.
extension ScreenTests {
    @Test func info() async throws {
        let phone = Given.phone(taking: try Given.home())
        let session = try await Given.chat(on: phone, info: Self.underWay)
        let worktree = try #require(phone.projects.first?.worktrees.last)
        phone.take(.update(try Given.checkout(of: worktree)))
        let page = InfoPage(
            worktree: worktree,
            chat: session,
            insets: EdgeInsets(),
            header: 1,
            follows: true
        )
        try await Screen.check("info", page.environment(phone))
    }

    /// A chat no Mac's layout shows has its info after it too, which the strip shows and a swipe
    /// back leaves.
    @Test func aSessionAloneHasItsInfoAfterIt() async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let thread = try #require(phone.threads[host]?.first)
        let page = SplitChatPage(
            tab: ChatTab(phone: phone, host: host, thread: thread.id, made: false),
            worktree: phone.projects.first?.worktrees.first,
            insets: EdgeInsets(),
            composer: 1,
            follows: true
        )
        .environment(Navigator(phone: phone))
        .environment(phone)
        try await Screen.host(page) { window in
            var pager: UIScrollView?
            _ = try await Screen.waitUntil {
                pager = Screen.firstDescendant(of: UIScrollView.self, in: window) {
                    $0.contentSize.width > $0.bounds.width + 50
                }
                return pager != nil
            }
            let scroll = try #require(pager)
            #expect(scroll.contentSize.width == scroll.bounds.width * 2)
            #expect(scroll.contentOffset.x == 0, "the chat doesn't show first")
        }
    }

    /// A chat's info with a subagent at work and a plan under way, its times a steady while ago.
    private static var underWay: String {
        func ago(_ minutes: Double) -> String {
            Date.now.addingTimeInterval(-minutes * 60 - 20)
                .formatted(Date.ISO8601FormatStyle(includingFractionalSeconds: true))
        }
        return """
            {"subagents":[
               {"id":"a","description":"Review the settle path","says":"Completed","working":false,
                "failed":false,"timed":{"from":"\(ago(9))","until":"\(ago(7))"}}],
             "context":{"percent":42,"says":"42 % · 84k of 200k","nearly_full":false},
             "progress":{"share":0.5,"percent":"50%","count":"1 of 3","closed":false,
               "timed":{"from":"\(ago(12))","until":null},
               "phases":[
                 {"id":"1","title":"Reproduce the flaky ledger test","detail":"Keep the seed.",
                  "status":"done","open":false,"timed":{"from":"\(ago(12))","until":"\(ago(8))"},
                  "count":"2/2","steps":[]},
                 {"id":"2","title":"Fix the rounding race in settle()",
                  "detail":"Settle under one lock so a concurrent post can't round twice.",
                  "status":"blocked","open":true,"timed":{"from":"\(ago(8))","until":null},"count":"1/2",
                  "steps":[
                    {"id":"2.1","title":"Hold the ledger lock across settle","detail":null,
                     "status":"done","open":false,"timed":{"from":"\(ago(8))","until":"\(ago(5))"}},
                    {"id":"2.2","title":"Run the suite 200 times with the seed",
                     "detail":"Any failure reopens 2.1.","status":"blocked","open":true,
                     "timed":{"from":"\(ago(5))","until":null}}]},
                 {"id":"3","title":"Note the cause in the ledger changelog","detail":null,
                  "status":"pending","open":false,"timed":null,"count":null,"steps":[]}],
               "note":{"kind":"waiting","says":"Waiting on you"},"doubted":null}}
            """
    }
}
