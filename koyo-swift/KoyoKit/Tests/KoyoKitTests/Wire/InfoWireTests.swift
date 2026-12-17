import Foundation
import Testing

@testable import KoyoWire

/// What a tab's info reads: the plan of a chat's task as `phone_host fixtures` captured it.
struct InfoWireTests {
    /// A plan its agent left partway: how far it has come, the phase it stopped in, and why nothing
    /// runs.
    @Test func aChatsInfoReadsThePlanOfItsTask() throws {
        guard
            case .thread(_, let view) = try Fixtures.decode(
                Update.self,
                "update-thread-plan.json"
            )
        else {
            Issue.record("a chat's update didn't read")
            return
        }
        let plan = try #require(view.info.progress)
        #expect(plan.phases.map(\.step.status) == [.done, .running, .pending])
        #expect(plan.phases.map(\.count) == ["2/2", "0/2", nil])
        #expect(plan.percent == "33%" && plan.count == "1 of 3" && !plan.closed)
        #expect(plan.note?.kind == .paused && plan.doubted == nil)
        let first = try #require(plan.phases.first?.step.timed)
        #expect(try #require(first.until) >= first.from)
        #expect(plan.phases[1].step.timed?.until == nil)
        #expect(plan.phases[2].step.timed == nil)
    }

    @Test func aCheckoutReadsItsChangesItsBranchAndItsPullRequest() throws {
        guard
            case .checkout(_, _, let checkout?) = try Fixtures.decode(
                Update.self,
                "update-checkout.json"
            )
        else {
            Issue.record("a checkout's update didn't read")
            return
        }
        #expect(checkout.added == 128 && checkout.removed == 14)
        #expect(checkout.next?.kind == .push)
        #expect(
            checkout.pullRequest?.says == "#42 Settle the ledger under one lock"
                && checkout.pullRequest?.state == .open
        )
    }
}
