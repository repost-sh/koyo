import Foundation
import Testing

@testable import KoyoKit
@testable import KoyoWire

/// What the screens say of the pool's devices and of what failed: beside a host's name, under a
/// host set up again, before removing this phone, and on the join screen.
struct WordsTests {
    @Test func whatAHostSaysBesideItsNameAndWhatAFailedJoinSays() throws {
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
                nil, nil, "Offline", nil, nil, "Reconnecting", "Set up again",
            ]
        )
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
        #expect(JoinMessage(other).text == "That host didn't know the code.")
        #expect(JoinMessage(typed: failures[0]) == .notACode)
        #expect(JoinMessage(typed: failures[1]) == JoinMessage(failures[1]))
        #expect(JoinMessage(typed: failures[2]) == .codeRefused)
        #expect(
            Set(failures.map { JoinMessage($0).text }).isSubset(of: [
                "That code didn't work.",
                "Can't reach 127.0.0.1:1. Check that Tailscale is connected.",
                "That host didn't know the code.",
            ])
        )
    }

    @Test func aServiceDownOnAHostThatAnsweredIsSaidSoAndNotThatTailscaleIsOff() throws {
        guard
            case .state(.member(let devices, _)) = try Fixtures.decode(
                Update.self,
                "state-every.json"
            )
        else {
            Issue.record("not a member")
            return
        }
        let server = try #require(devices.first { $0.services[.terminals] == .down })
        let failed = PhoneFailure(.service(.terminals, detail: "term isn't running"), says: "")
        #expect(
            Words.failed(failed, host: server)
                == "Koyo's terminal service isn't running on \(server.name)."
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

    @Test func aDeviceThatJoinedIsSaidByItsName() throws {
        guard
            case .state(.member(let devices, _)) = try Fixtures.decode(
                Update.self,
                "state-member.json"
            ),
            let device = devices.first
        else {
            Issue.record("not a member")
            return
        }
        #expect(Words.joined(device) == "\(device.name) joined your devices.")
    }

    @Test(arguments: [(30.4, "30s"), (59.9, "59s"), (8 * 60.0, "8m"), (65 * 60.0, "1h 05m")])
    func aPlansTimeIsSaidAsTheMacSaysIt(length: TimeInterval, said: String) {
        #expect(Words.span(length) == said)
    }
}
