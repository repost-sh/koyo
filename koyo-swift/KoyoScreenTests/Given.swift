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
    static func phone(taking updates: [Update]) -> Phone {
        let phone = Phone(
            folder: URL.temporaryDirectory.appending(path: UUID().uuidString),
            name: "iPhone",
            release: "0.1.0",
            commit: String(repeating: "0", count: 40),
            clock: ContinuousClock()
        )
        for update in updates {
            phone.take(.update(update))
        }
        return phone
    }

    /// The pool of seven devices in every state.
    static func pool() throws -> Update { try read(Update.self, "state-every") }

    /// A phone in the pool of the scratch host, koyo-macbook, with its projects, its chat and its
    /// terminal listed.
    static func home() throws -> [Update] {
        let host = try macbook()
        guard case .threads(let threads) = try answer("answer-threads"),
            case .terminals(let terminals) = try answer("answer-terminals")
        else { throw Unexpected(file: "answer-threads or answer-terminals") }
        return [
            try read(Update.self, "state-member"),
            try read(Update.self, "update-projects"),
            .threads(host: host, threads: threads),
            .terminals(host: host, terminals: terminals),
        ]
    }

    /// The pool as the phone says it while it calls the scratch host again, its gateway gone.
    static func reconnecting() throws -> Update { try read(Update.self, "state-reconnecting") }

    /// The scratch host, as its projects' worktrees name it.
    static func macbook() throws -> DeviceKey {
        guard case .projects(let projects) = try read(Update.self, "update-projects"),
            let host = projects.first?.worktrees.first?.host
        else { throw Unexpected(file: "update-projects") }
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
