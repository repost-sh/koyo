import KoyoPhone
import KoyoWire
import SwiftUI

/// One row of a chat's timeline, drawn as the Mac's timeline draws it (`chat/rows.rs`), from what
/// the row names in its thread and the words the core sends with it, which are the Mac's
/// (`koyo_agent_wire::words`): the person's messages in bubbles on the trailing side, the agent's
/// answers typeset from their markdown, its work as quiet lines marked by their kind, each
/// showing as much of what it gave back as the verbosity chose and opening on a touch, what a
/// live run works on under a glow, the files a run changed and what an agent asks on cards of
/// their own, and the rest as quiet lines.
struct RowView: View {
    let row: Row
    let view: ThreadView
    let session: ChatSession

    private var words: RowWords { row.words }

    var body: some View {
        switch row.kind {
        case .user(let item, _):
            UserMessage(item: view.items[item])
        case .answer(let item, _, _):
            if case .assistantText(let text) = view.items[item].body {
                MarkdownView(text: text)
            }
        case .work:
            WorkGroup(line: words.line, steps: steps, folded: false)
        case .subagents(let items):
            SubagentsCard(
                agents: zip(items, words.lines).compactMap { item, line in
                    if case .subagent(let agent) = view.items[item].body {
                        (agent, line)
                    } else {
                        nil
                    }
                }
            )
        case .live(let item):
            LiveLine(line: words.line ?? "", working: item.map { view.items[$0].id })
        case .fold:
            WorkGroup(line: words.line, steps: steps, folded: true)
        case .request(_, let request, let asking):
            RequestCard(
                request: view.requests[request],
                asking: asking,
                words: words,
                session: session
            )
        case .compaction:
            said(words.line, systemImage: "arrow.down.right.and.arrow.up.left")
        case .notice(let item):
            let level =
                if case .notice(let level, _) = view.items[item].body { level } else {
                    NoticeLevel.info
                }
            Label(
                words.line ?? "",
                systemImage: level == .info ? "info.circle" : "exclamationmark.triangle"
            )
            .font(.callout)
            .foregroundStyle(level == .error ? Palette.failed : Palette.muted)
        case .failure:
            Label(words.line ?? "", systemImage: "exclamationmark.octagon")
                .font(.callout)
                .foregroundStyle(Palette.failed)
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(
                    Palette.failed.opacity(0.12),
                    in: .rect(cornerRadius: Metrics.Chat.cardCorners, style: .continuous)
                )
        case .stopped:
            said(words.line, systemImage: "stop.circle")
        case .files(let run):
            FilesCard(line: words.line, files: view.runs[run].files)
        case .queued(let run):
            Text(view.runs[run].prompt.text)
                .padding(Metrics.Chat.bubble)
                .overlay {
                    RoundedRectangle(cornerRadius: Metrics.Chat.bubbleCorners, style: .continuous)
                        .strokeBorder(Palette.muted, style: StrokeStyle(lineWidth: 1, dash: [4]))
                }
                .padding(.leading, Metrics.Chat.bubbleInset)
                .frame(maxWidth: .infinity, alignment: .trailing)
        }
    }

    /// The steps of work the row shows, each with its line: a row of one step says it in its
    /// line, a row of several and a fold in a line for each.
    private var steps: [WorkGroup.Step] {
        let lines = words.lines.isEmpty ? [words.line ?? ""] : words.lines
        return zip(row.work, lines).map { shown, line in
            WorkGroup.Step(item: view.items[shown.item], line: line, shows: shown.shows)
        }
    }

    /// A line of the row's own, quiet.
    private func said(_ line: String?, systemImage: String) -> some View {
        Label(line ?? "", systemImage: systemImage)
            .font(.callout)
            .foregroundStyle(Palette.muted)
    }

    /// The room under a row of `kind` before the next, as the Mac leaves it (`gap_after`): none
    /// between the pieces of one answer, a little after work, more after a message or an answer,
    /// and most after the rest.
    static func gap(after kind: RowKind) -> CGFloat {
        switch kind {
        case .answer(_, _, last: false): 0
        case .work, .fold, .live, .subagents: 10
        case .user, .answer, .queued: 14
        default: 18
        }
    }
}
