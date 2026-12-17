import KoyoPhone
import KoyoWire
import SwiftUI

/// One row of a chat's timeline, drawn as the Mac's timeline draws it (`chat/rows.rs`), from what
/// the row shows of its chat and the words the core sends with it, which are the Mac's
/// (`koyo_agent_wire::words`): the person's messages in bubbles on the trailing side, the agent's
/// answers typeset from their markdown and revealed word by word as they stream in, its work as quiet lines marked by their kind, each
/// showing as much of what it gave back as the verbosity chose and opening on a touch, what a
/// live run works on under a glow, the files a run changed and what an agent asks on cards of
/// their own, and the rest as quiet lines; with the room the Mac leaves under it. It reads its
/// row alone, so it's drawn again only as that row changes.
struct RowView: View {
    let row: ChatRow
    let session: ChatSession

    var body: some View {
        shown(row.shows, words: row.row.words)
            .padding(.bottom, Self.gap(after: row.row.kind))
    }

    @ViewBuilder
    private func shown(_ shows: RowShows, words: RowWords) -> some View {
        switch shows {
        case .user(let item):
            UserMessage(item: item)
        case .answer(let item):
            if case .assistantText(let text) = item.body {
                AnswerView(text: text, streams: item.status == .running)
            }
        case .work(let steps, let folded):
            WorkGroup(line: words.line, steps: steps, folded: folded, session: session)
        case .subagents(let agents):
            SubagentsCard(agents: agents, provider: session.thread?.provider)
        case .live(let working):
            LiveLine(line: words.line ?? "", working: working)
        case .request(let request, let asking):
            RequestCard(request: request, asking: asking, words: words, session: session)
        case .compaction:
            said(words.line, systemImage: "arrow.down.right.and.arrow.up.left")
        case .notice(let level):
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
        case .files(let files):
            FilesCard(line: words.line, files: files)
        case .queued(let text):
            Text(text)
                .padding(Metrics.Chat.bubble)
                .overlay {
                    RoundedRectangle(cornerRadius: Metrics.Chat.bubbleCorners, style: .continuous)
                        .strokeBorder(Palette.muted, style: StrokeStyle(lineWidth: 1, dash: [4]))
                }
                .padding(.leading, Metrics.Chat.bubbleInset)
                .frame(maxWidth: .infinity, alignment: .trailing)
        }
    }

    /// A line of the row's own, quiet.
    private func said(_ line: String?, systemImage: String) -> some View {
        Label(line ?? "", systemImage: systemImage)
            .font(.callout)
            .foregroundStyle(Palette.muted)
    }

    /// The room under a row of `kind` before the next, matching the Mac's spacing (`gap_after`)
    /// except every piece of an answer keeps room below it because the phone renders no hover-meta
    /// bar under answers: a little after work, more after a message or an answer, and most after
    /// the rest.
    static func gap(after kind: RowKind) -> CGFloat {
        switch kind {
        case .work, .fold, .live, .subagents: 10
        case .user, .answer, .queued: 14
        default: 18
        }
    }
}
