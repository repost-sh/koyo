/// What an agent runs beside its turn: its subagents at work, and the tasks it has in the
/// background, as a shell or a Monitor, which it goes on from as they end (`Beside`).
package struct Beside: Decodable, Hashable, Sendable {
    package let subagents: Int
    package let tasks: Int

    package init(subagents: Int = 0, tasks: Int = 0) {
        self.subagents = subagents
        self.tasks = tasks
    }
}

/// What's at work for a chat, or for several put together (`koyo_chat_api::work::Work`).
package struct Work: Decodable, Hashable, Sendable {
    /// Who's at it.
    package enum Pace: Hashable, Sendable {
        /// No agent, only what one left running in the background and goes on from.
        case background
        /// An agent: a turn runs, or a subagent.
        case agent
    }

    /// A turn runs, and isn't waiting on a person.
    package let turn: Bool
    package let beside: Beside

    package init(turn: Bool = false, beside: Beside = Beside()) {
        self.turn = turn
        self.beside = beside
    }

    /// How it goes; nil for nothing at work.
    package var pace: Pace? {
        if turn || beside.subagents > 0 { return .agent }
        return beside.tasks > 0 ? .background : nil
    }

    package static func + (one: Work, other: Work) -> Work {
        Work(
            turn: one.turn || other.turn,
            beside: Beside(
                subagents: one.beside.subagents + other.beside.subagents,
                tasks: one.beside.tasks + other.beside.tasks
            )
        )
    }
}

/// What a chat or a terminal has for the person.
package enum Attention: String, Decodable, Hashable, Sendable {
    /// It finished, and they haven't looked since.
    case unread
    /// It failed, and they haven't looked since.
    case failed
    /// It waits for them.
    case needsYou = "needs_you"

    /// Of `one` and `other`, the more urgent.
    static func moreUrgent(_ one: Attention?, _ other: Attention?) -> Attention? {
        [.needsYou, .failed, .unread].first { $0 == one || $0 == other }
    }
}

/// What goes on in a chat or a terminal, as the Mac's row of it says and the core works it out
/// (`koyo_chat_api::activity::Activity`), or in several put together: all their work, and the
/// most urgent of what they have for the person, each said whatever the other is.
package struct Activity: Decodable, Hashable, Sendable {
    package let work: Work
    package let attention: Attention?

    package init(work: Work = Work(), attention: Attention? = nil) {
        self.work = work
        self.attention = attention
    }

    /// Whether it works or waits for the person, all of which closing it ends.
    package var atWork: Bool { work.pace != nil || attention == .needsYou }

    package static func + (one: Activity, other: Activity) -> Activity {
        Activity(
            work: one.work + other.work,
            attention: .moreUrgent(one.attention, other.attention)
        )
    }
}

extension Sequence where Element == Activity {
    /// What goes on in them all.
    package var together: Activity { reduce(Activity(), +) }
}
