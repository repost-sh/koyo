import Foundation
import KoyoPhone
import Testing

@testable import KoyoWire

/// The home as the core writes it reads: the projects in their spaces, each worktree on its host
/// with its rows, and each row with its sessions, as the core arranged them.
struct HomeWireTests {
    private func home(_ name: String) throws -> Home {
        guard case .home(let home) = try Fixtures.decode(Update.self, name) else {
            throw Unread(name: name)
        }
        return home
    }

    private struct Unread: Error {
        let name: String
    }

    @Test func aHomeOfNoMacsSpacesIsTheOneSpaceOfEveryProjectEachWorktreeOnItsHost() throws {
        guard
            case .state(.member(let devices, _)) = try Fixtures.decode(
                Update.self,
                "state-member.json"
            )
        else {
            Issue.record("the pool didn't read")
            return
        }
        let host = try #require(devices.first { $0.state == .connected })
        let alone = try home("update-home.json")
        #expect(alone.spaces.count == 1)
        let space = try #require(alone.spaces.first)
        #expect(space.id == nil && space.name == nil && space.shown)
        #expect(space.projects.map(\.name) == ["koyo", "site"])
        #expect(Set(space.projects.map(\.key)).count == 2)
        let koyo = try #require(space.projects.first)
        #expect(koyo.worktrees.map(\.worktree.head) == [.branch("main"), .branch("side")])
        #expect(koyo.worktrees.map(\.worktree.main) == [true, false])
        #expect(alone.hosts.map(\.key) == [host.key], "the host, by its key")
        #expect(
            alone.picked == nil && alone.hosts.allSatisfy { $0.chatsHeard && $0.terminalsHeard }
        )
        let inWorktrees = alone.hosts.allSatisfy(\.loose.isEmpty)
        #expect(inWorktrees, "each session in its worktree")
        let worktrees = alone.worktrees
        #expect(worktrees.allSatisfy { $0.worktree.host == host.key })
        #expect(worktrees.allSatisfy { $0.worktree.ready && $0.worktree.said == nil })
        let rows = try #require(worktrees.first).rows
        #expect(rows.count == 2)
        #expect(
            rows.allSatisfy { if case .session(_, nil) = $0 { true } else { false } },
            "the Mac's app not running, its sessions stand alone"
        )
    }

    @Test func aHomeInAMacsSpacesListsItsProjectsInTheSpaceItsSidebarHasThemIn() throws {
        let spaced = try home("update-home-spaces.json")
        #expect(spaced.spaces.map(\.name) == ["Work", "Side"])
        #expect(spaced.spaces.map(\.shown) == [true, false])
        #expect(spaced.spaces.allSatisfy { $0.id != nil })
        #expect(spaced.spaces[0].projects.map(\.name) == ["koyo", "site"])
        #expect(spaced.spaces[1].projects.isEmpty)
    }

    @Test func aRowIsATabOfTheMacsWithItsSessionsOrASessionAloneWithItsMoveBackInTheGroup()
        throws
    {
        let made = try home("update-home-made.json")
        let main = try #require(made.worktrees.first)
        #expect(main.worktree.main)
        let rows = main.rows
        guard rows.count == 3, case .tab(let split) = rows[0], case .tab(let group) = rows[1],
            case .session(.terminal(_, let alone), let toGroup?) = rows[2]
        else {
            Issue.record("the rows read otherwise: \(rows)")
            return
        }
        #expect((split.place, split.tabs, split.group) == (0, 3, nil))
        #expect(split.tab.pages.map(\.kind) == [.terminal, .chat])
        #expect(split.sessions.count == 2)
        #expect((group.place, group.group) == (1, "Terminals"))
        #expect(group.tab.pages.map(\.terminal) == ["term_grouped"])
        #expect(alone.record.handle == "term_alone")
        #expect((toGroup.pane, toGroup.terminal) == (5, "term_alone"))
        #expect(toGroup.mac == split.mac)
    }
}
