import SwiftUI
import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// The bubbles of a chat, of every size: how they hug what's short, make room for what isn't, point at
/// who said it and say when.
extension ScreenTests {
    /// What the person said, a message after the other, and what the agent answered.
    struct Exchange: Sendable {
        let said: [String]
        let answers: [String]
        /// Whether its answers came while the person was away.
        var unread = false
    }

    @Test(arguments: [
        ("chat-said", said), ("bubbles-short", short), ("bubbles-paragraph", paragraph),
        ("bubbles-list", list), ("bubbles-unread", unread),
    ])
    func bubbles(screen: String, exchanges: [Exchange]) async throws {
        let phone = Given.phone(taking: try Given.home())
        let host = try Given.macbook()
        let base = try Given.threadUpdate("update-thread-said")
        let view = try Self.thread(from: base.view, saying: exchanges)
        let session = phone.chat(ChatKey(host: host, thread: view.id))
        await session.open()?.value
        phone.take(.update(.thread(host: host, view: view)))
        try await Screen.check(screen, Self.page(of: session, on: phone))
    }

    /// A message long enough to be cut: its link, its code and Show More read on the accent its bubble
    /// is filled with, and its answer's link, table and code on a quiet one.
    private nonisolated static let said = [
        Exchange(
            said: [
                """
                The two PDFs are built, **ready to sign**, at `signedFilePath(address, file)` on \
                http://koyo.localhost:4321, as [the plan](https://koyo.dev/plan) says.

                - [x] The agreement
                - [ ] The order form

                > Nothing is committed yet.

                Send the first envelope from a deal once the checks pass, then tell me what came back.
                """
            ],
            answers: [
                """
                Sent. [The envelope](https://koyo.dev/envelope) waits for `ana@example.com`:

                | File | Pages | Signed |
                |---|---|---|
                | Agreement | 12 | No |
                | Order form | 2 | No |

                ```sh
                koyo envelope status --watch --every 30s --deal 4321
                ```
                """
            ]
        )
    ]

    /// Words and lines, some one after the other: only the last each side said points at them.
    private nonisolated static let short = [
        Exchange(said: ["Morning"], answers: ["Morning! What are we building?"]),
        Exchange(
            said: ["Is it on?", "And the tests?"],
            answers: ["It's on.", "The tests pass, all 1,391 of them.", "Shall I ship it?"]
        ),
        Exchange(said: ["Ok"], answers: ["Shipped"]),
        Exchange(said: ["👍"], answers: ["See [the release](https://koyo.dev) on GitHub."]),
    ]

    private nonisolated static let paragraph = [
        Exchange(
            said: [
                """
                The ledger's test fails about once in forty runs, always in the evening, and never on \
                my machine. I think two of them share a folder.
                """
            ],
            answers: [
                "Found it.",
                """
                Two tests write to the same `ledger.sqlite`, and whichever ends first deletes the \
                folder while the other still reads from it. It takes a slow disk to show, which is \
                why it only fails in the evening, when the backup runs. I gave each test a folder of \
                its own and ran the suite two hundred times without a failure.
                """,
            ]
        ),
        Exchange(said: ["Perfect, commit it"], answers: ["Done, on `main`."]),
    ]

    private nonisolated static let list = [
        Exchange(
            said: ["What's left before we ship?"],
            answers: [
                """
                ## Before 0.1.34

                1. Run the suite with seed `7731`
                2. Read [the notes](https://koyo.dev/notes)
                3. Tag it

                - [x] Changelog
                - [ ] Notarized

                > Nothing goes out on a Friday.
                """
            ]
        ),
        Exchange(
            said: ["Then:\n- tag it\n- tell Ana"],
            answers: ["```sh\ngit tag v0.1.34\n```"]
        ),
    ]

    /// What came while the person was away, under the line that says how much.
    private nonisolated static let unread = [
        Exchange(said: ["Morning"], answers: ["Morning! What are we building?"]),
        Exchange(
            said: ["Fix the ledger's flaky test", "And tell me what it was"],
            answers: [
                "Looking.",
                "Found it: two tests share a folder, and one deletes it while the other reads.",
                "Fixed, and the suite passed 200 times.",
                "Shall I commit it?",
            ],
            unread: true
        ),
    ]

    /// `count` deployments, one asked for after the other.
    static func deploys(_ count: Int) -> [Exchange] {
        (0..<count).map { turn in
            Exchange(
                said: ["Deploy turn \(turn) to production and report status."],
                answers: [
                    """
                    Turn \(turn) is already deploying. The API image is building and the three \
                    dashboards are rolling out cleanly.
                    """
                ]
            )
        }
    }

    /// The chat of `base` with `exchanges` said in it, a turn each, the last answer still being
    /// written while it's `live`.
    static func thread(
        from base: ThreadView,
        saying exchanges: [Exchange],
        live: Bool = false
    ) throws -> ThreadView {
        var items: [[String: Any]] = []
        var rows: [[String: Any]] = []
        var runs: [[String: Any]] = []
        for (turn, exchange) in exchanges.enumerated() {
            let writes = live && turn == exchanges.count - 1
            let nothing: [[String: Any]] = []
            runs.append([
                "id": "run-\(turn)",
                "status": writes ? "running" : "completed",
                "prompt": ["text": exchange.said.first ?? "", "attachments": nothing],
                "files": nothing,
                "usage": ["contextTokens": 48_000, "contextWindow": 200_000],
            ])
            for (kind, texts) in [("user", exchange.said), ("answer", exchange.answers)] {
                let isAnswer = kind == "answer"
                if isAnswer, exchange.unread {
                    rows.append([
                        "id": ["unread": "answer-\(turn)-0"],
                        "seq": texts.count,
                        "kind": ["unread": ["count": texts.count]],
                        "words": [
                            "line": "\(texts.count) unread messages", "lines": [] as [String],
                        ],
                        "work": nothing,
                    ])
                }
                for (at, text) in texts.enumerated() {
                    let id = "\(kind)-\(turn)-\(at)"
                    let last = at == texts.count - 1
                    var place: [String: Any] = [
                        "item": items.count, "run": turn, "tail": last, "close": !last,
                    ]
                    if isAnswer { place["last"] = last }
                    rows.append([
                        "id": ["item": id],
                        "seq": items.count + 1,
                        "kind": [kind: place],
                        "words": ["line": NSNull(), "lines": [] as [String]],
                        "work": nothing,
                    ])
                    items.append([
                        "id": id,
                        "runId": "run-\(turn)",
                        "status": writes && isAnswer && last ? "running" : "completed",
                        "kind": isAnswer ? "assistant_text" : "user_message",
                        "at": Given.halfPastTwo,
                        "payload": [
                            "text": text, isAnswer ? "images" : "attachments": nothing,
                        ] as [String: Any],
                    ])
                }
            }
        }
        let payload: [String: Any] = [
            "id": base.id,
            "thread": [
                "id": base.thread.id,
                "provider": base.thread.provider.id,
                "cwd": base.thread.cwd,
                "title": base.thread.title,
                "fast": false,
                "tabOpen": true,
            ] as [String: Any],
            "work": ["turn": false, "beside": ["subagents": 0, "tasks": 0]] as [String: Any],
            "info": ["subagents": [] as [[String: Any]]],
            "runs": runs,
            "items": items,
            "requests": [] as [[String: Any]],
            "rows": rows,
        ]
        let data = try JSONSerialization.data(withJSONObject: payload)
        return try JSONDecoder().decode(ThreadView.self, from: data)
    }
}
