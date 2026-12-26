import Foundation
import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// What the screens are shown: what the core said, as `script/phone` captured it from a scratch
/// host (`phone_host fixtures`) in KOYO_FIXTURES, read with the scratch host's folder,
/// KOYO_FIXTURE_HOST, said as a person's home is, so a path shows the same in every checkout; and
/// a phone taking it as it takes what its core says, its core never started.
@MainActor
enum Given {
    /// A phone that has taken `updates`, in order.
    static func phone(taking updates: [Update], onTailscale: Bool = true) -> Phone {
        let phone = Phone(
            folder: URL.temporaryDirectory.appending(path: UUID().uuidString),
            name: "iPhone",
            release: "0.1.0",
            commit: String(repeating: "0", count: 40),
            clock: ContinuousClock(),
            looksForTailscale: { onTailscale }
        )
        for update in updates {
            phone.take(.update(update))
        }
        return phone
    }

    /// The pool of seven devices in every state.
    static func pool() throws -> Update { try read(Update.self, "state-every") }

    /// A phone in the pool of the scratch host, koyo-macbook, with the home the core made of it:
    /// its projects in the one space, a chat and a terminal open in the main checkout of `koyo`,
    /// and each worktree's sessions standing alone, as the core lists them while the Mac's app
    /// doesn't run.
    static func home() throws -> [Update] {
        [try member(), .home(try listed()), try accounts(claudes)]
    }

    /// The scratch host's accounts, `listed`.
    static func accounts(_ listed: [Account]) throws -> Update {
        .accounts(host: try macbook(), accounts: listed)
    }

    /// Two accounts of Claude's, the first in use, its week nearly used and its 5 hours over the
    /// line; and a Google profile in use.
    static let claudes = [
        account(
            "ana@example.com",
            of: .claude,
            inUse: true,
            using: [("7 days", 78, 79.5), ("5 hours", 93, 2.2), ("Fable 5.2", 31, 79.5)]
        ),
        account("bob@example.com", of: .claude, inUse: false, using: [("7 days", 12, 130.5)]),
    ]
    static let google = account(
        "ana@example.com",
        of: .antigravity,
        inUse: true,
        plan: "Google AI Pro",
        using: [("7 days", 18, 50.5)]
    )

    /// An account read four and a half minutes ago, each of its windows by its name, the percent
    /// used and the hours until it resets.
    private static func account(
        _ name: String,
        of provider: Provider,
        inUse: Bool,
        plan: String? = nil,
        using windows: [(String, Double, Double)]
    ) -> Account {
        let after = { (seconds: Double) in
            UInt64((Date.now.timeIntervalSince1970 + seconds) * 1000)
        }
        return Account(
            id: name,
            provider: provider,
            name: name,
            inUse: inUse,
            plan: plan,
            windows: windows.map { name, percent, hours in
                Account.Window(name: name, percent: percent, resetsAt: after(hours * 3600))
            },
            readAt: after(-270)
        )
    }

    /// The pool of the scratch host, koyo-macbook, as this phone joined it.
    static func member() throws -> Update {
        try read(Update.self, "state-member")
    }

    /// The home the core made of the scratch host (`home`).
    static func listed() throws -> Home {
        guard case .home(let home) = try read(Update.self, "update-home") else {
            throw Unexpected(file: "update-home")
        }
        return home
    }

    /// The projects of `home`, in its order.
    static func projects(of home: Home) -> [Project] {
        home.spaces.flatMap(\.projects).map(\.project)
    }

    /// `home` with the rows of each worktree as `rows` gives them, of its id and its rows.
    static func rearranged(
        _ home: Home,
        _ rows: (String, [HomeRow]) -> [HomeRow]
    ) -> Home {
        Home(
            spaces: home.spaces.map { space in
                HomeSpace(
                    id: space.id,
                    name: space.name,
                    shown: space.shown,
                    projects: space.projects.map { project in
                        HomeProject(
                            key: project.key,
                            name: project.name,
                            worktrees: project.worktrees.map {
                                HomeWorktree(
                                    worktree: $0.worktree,
                                    rows: rows($0.worktree.id, $0.rows),
                                    untold: $0.untold
                                )
                            }
                        )
                    }
                )
            },
            hosts: home.hosts
        )
    }

    /// The first chat `home` lists, and the first terminal, with the host they're on.
    static func sessions(of home: Home) throws -> (DeviceKey, ThreadSummary, TerminalSummary) {
        let chat = home.sessions.lazy.compactMap { session -> (DeviceKey, ThreadSummary)? in
            if case .chat(let host, let thread) = session { (host, thread) } else { nil }
        }.first
        let terminal = home.sessions.lazy.compactMap { session -> TerminalSummary? in
            if case .terminal(_, let listed) = session { listed } else { nil }
        }.first
        guard let chat, let terminal else { throw Unexpected(file: "update-home") }
        return (chat.0, chat.1, terminal)
    }

    /// The pool as the phone says it while it calls the scratch host again, its gateway gone.
    static func reconnecting() throws -> Update { try read(Update.self, "state-reconnecting") }

    /// The pool as the phone says it once a call to the scratch host failed; with `address`, as
    /// though it listened there.
    static func offline(at address: String? = nil) throws -> Update {
        let update = try read(Update.self, "state-offline")
        guard let address, case .state(.member(let devices, let joins)) = update else {
            return update
        }
        let moved = devices.map { device in
            Device(
                key: device.key,
                name: device.name,
                address: device.address.map { _ in address },
                build: device.build,
                system: device.system,
                state: device.state,
                services: device.services
            )
        }
        return .state(.member(devices: moved, joins: joins))
    }

    /// The scratch host, as its home's worktrees name it.
    static func macbook() throws -> DeviceKey {
        guard let host = try listed().worktrees.first?.worktree.host else {
            throw Unexpected(file: "update-home")
        }
        return host
    }

    /// A layout update from `name` (default `"update-layout"`), with its placeholder terminal and
    /// chat bound to the fixture home's handles so a session's screen resolves the split tab in
    /// full.
    static func layout(
        _ name: String = "update-layout",
        terminal: String,
        chat: String
    ) throws -> Update {
        try read(Update.self, name, replacing: ["term_1": terminal, "thread-1": chat])
    }

    /// The scratch host's chat on `phone`, followed, as the capture `name` has it, its rows those
    /// of an agent's work unless another is named, and its info `info`, as the core writes it, in
    /// place of its own when it's given.
    static func chat(
        on phone: Phone,
        as name: String = "update-thread-work",
        info: String? = nil
    ) async throws -> ChatSession {
        let (host, view) = try threadUpdate(name, info: info)
        let session = phone.chat(ChatKey(host: host, thread: view.id))
        await session.open()?.value
        phone.take(.update(.thread(host: host, view: view)))
        return session
    }

    /// A captured `Update.thread` fixture, decoded with its host and view, its info `info` in place
    /// of its own when it's given.
    static func threadUpdate(
        _ name: String,
        info: String? = nil
    ) throws -> (host: DeviceKey, view: ThreadView) {
        guard case .thread(let host, let view) = try read(Update.self, name) else {
            throw Unexpected(file: name)
        }
        guard let info else { return (host, view) }
        let given = try JSONDecoder().decode(ChatInfo.self, from: Data(info.utf8))
        let shown = ThreadView(
            id: view.id,
            thread: view.thread,
            work: view.work,
            info: given,
            held: view.held,
            runs: view.runs,
            items: view.items,
            requests: view.requests,
            rows: view.rows
        )
        return (host, shown)
    }

    /// What's followed of the checkout of `worktree`: changes, commits to push and a pull request.
    static func checkout(of worktree: Worktree) throws -> Update {
        guard case .checkout(_, _, let checkout) = try read(Update.self, "update-checkout") else {
            throw Unexpected(file: "update-checkout")
        }
        return .checkout(host: worktree.host, worktree: worktree.id, checkout: checkout)
    }

    /// The answer captured as `name`.
    static func answer(_ name: String) throws -> Answer {
        try read(Outcome.self, name).result.get()
    }

    /// Half past two this afternoon where the test runs, as a host writes it: when every message
    /// shown was said, so its bubble reads the same whenever and wherever it's drawn.
    static let halfPastTwo: String = {
        let day = Calendar.current.startOfDay(for: .now)
        let time = Calendar.current.date(bySettingHour: 14, minute: 30, second: 0, of: day) ?? day
        return time.formatted(Date.ISO8601FormatStyle(includingFractionalSeconds: true))
    }()

    /// What was captured as `name`, read as `type`.
    private static func read<T: Decodable>(
        _ type: T.Type,
        _ name: String,
        replacing substitutions: [String: String] = [:]
    ) throws -> T {
        let environment = ProcessInfo.processInfo.environment
        let folder = try #require(
            environment["KOYO_FIXTURES"],
            "KOYO_FIXTURES names no folder: script/phone test captures the core's fixtures"
        )
        let scratch = try #require(
            environment["KOYO_FIXTURE_HOST"],
            "KOYO_FIXTURE_HOST names no folder: script/phone test names the scratch host's"
        )
        let file = URL(filePath: folder).appending(path: "\(name).json")
        var text = try String(contentsOf: file, encoding: .utf8)
            .replacingOccurrences(of: scratch, with: "/Users/me")
        text.replace(/"at"\s*:\s*"[^"]*"/, with: "\"at\":\"\(halfPastTwo)\"")
        for (source, target) in substitutions {
            text = text.replacingOccurrences(of: source, with: target)
        }
        return try JSONDecoder().decode(T.self, from: Data(text.utf8))
    }

    /// A capture that holds another update or answer than its name says.
    struct Unexpected: Error {
        let file: String
    }
}
