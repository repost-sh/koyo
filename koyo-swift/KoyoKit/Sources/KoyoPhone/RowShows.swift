import KoyoWire

/// What a row of an open chat shows, read from the places in the chat its kind names: all a screen
/// draws it from beside the row's own words and work, so it's drawn from the row alone.
package enum RowShows: Hashable, Sendable {
    /// The person's message, its bubble pointing at them with a `tail`.
    case user(Item, tail: Bool)
    /// An answer of the agent's, its bubble pointing at it with a `tail`.
    case answer(Item, tail: Bool)
    /// Work, each step as the core shows it: a row of work's, or a settled run's fold's, `folded`.
    case work([WorkStep], folded: Bool)
    /// Subagents, each with what it's doing or did.
    case subagents([SubagentShown])
    /// What a live run works on, by its item's id; nil before there's anything to say.
    case live(working: String?)
    /// What the agent asks; `asking` while it's the one a person can answer now.
    case request(AgentRequest, asking: Bool)
    /// A note in the chat, at its level.
    case notice(NoticeLevel)
    /// The files a run changed.
    case files([FileChange])
    /// A message waiting its turn: the run that waits to send it, with what it will say and
    /// send.
    case queued(Run)
    /// A compaction, a failure, a stop and where what's unread starts, which say no more than their
    /// words.
    case compaction
    case failure
    case stopped
    case unread

    /// The markdown text of an assistant answer row; nil for all other row kinds.
    package var answerText: String? {
        if case .answer(let item, _) = self, case .assistantText(let text, _) = item.body {
            return text
        }
        return nil
    }

    /// What `row` of `view` shows.
    package init(_ row: Row, in view: ThreadView) {
        switch row.kind {
        case .user(let item, _, let tail, _): self = .user(view.items[item], tail: tail)
        case .answer(let item, _, _, let tail, _): self = .answer(view.items[item], tail: tail)
        case .work, .fold:
            let steps = row.work.map { WorkStep(item: view.items[$0.item], shown: $0) }
            if case .fold = row.kind {
                self = .work(steps, folded: true)
            } else {
                self = .work(steps, folded: false)
            }
        case .subagents(let items):
            self = .subagents(
                zip(items, row.words.lines).compactMap { item, line in
                    if case .subagent(let agent) = view.items[item].body {
                        SubagentShown(agent: agent, line: line)
                    } else {
                        nil
                    }
                }
            )
        case .live(let item): self = .live(working: item.map { view.items[$0].id })
        case .request(_, let request, let asking):
            self = .request(view.requests[request], asking: asking)
        case .notice(let item):
            let level: NoticeLevel =
                if case .notice(let level, _) = view.items[item].body { level } else { .info }
            self = .notice(level)
        case .files(let run): self = .files(view.runs[run].files)
        case .queued(let run): self = .queued(view.runs[run])
        case .compaction: self = .compaction
        case .failure: self = .failure
        case .stopped: self = .stopped
        case .unread: self = .unread
        }
    }

    /// The items it shows that text streams into, by their ids.
    package var streaming: [String] {
        switch self {
        case .answer(let item, _) where item.streams: [item.id]
        case .work(let steps, _): steps.map(\.item).filter(\.streams).map(\.id)
        default: []
        }
    }

    /// What it shows once `text` grew at the end of `item`'s, an item it shows.
    package func growing(_ item: String, by text: String) -> RowShows {
        switch self {
        case .answer(let held, let tail) where held.id == item:
            .answer(held.appending(text), tail: tail)
        case .work(let steps, let folded):
            .work(
                steps.map { step in
                    step.item.id == item
                        ? WorkStep(item: step.item.appending(text), shown: step.shown) : step
                },
                folded: folded
            )
        default: self
        }
    }
}

/// A step of work a row shows: its item, and how the core shows it.
package struct WorkStep: Hashable, Sendable, Identifiable {
    package let item: Item
    package let shown: WorkShown

    package var id: String { item.id }
}

/// A subagent a row lists, and what it's doing or did, as the row's words say.
package struct SubagentShown: Hashable, Sendable {
    package let agent: ItemBody.Subagent
    package let line: String
}
