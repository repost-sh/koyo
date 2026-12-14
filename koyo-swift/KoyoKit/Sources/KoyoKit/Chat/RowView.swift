import SwiftUI

/// One row of a chat's timeline, drawn as the Mac's timeline draws it (`chat/rows.rs`), from what
/// the row names in its thread and the words the core sends with it, which are the Mac's
/// (`koyo_agent_wire::words`): the person's messages in bubbles on the trailing side, the agent's
/// answers typeset from their markdown, work folded into compact cards of a line each, the files
/// a run changed and what an agent asks on cards of their own, and the rest as quiet lines.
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
        case .work(let items):
            WorkCard(
                line: words.line,
                steps: zip(items, words.lines).map { item, line in
                    WorkCard.Step(id: view.items[item].id, line: line, item: view.items[item])
                }
            )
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
        case .live:
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                ProgressView().controlSize(.small)
                Text(words.line ?? "").foregroundStyle(Palette.muted)
            }
            .font(.callout)
        case .fold(let run):
            WorkCard(
                line: words.line,
                steps: words.lines.enumerated().map { at, line in
                    WorkCard.Step(id: "\(view.runs[run].id)-\(at)", line: line, item: nil)
                }
            )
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
                    in: .rect(cornerRadius: 14, style: .continuous)
                )
        case .stopped:
            said(words.line, systemImage: "stop.circle")
        case .files(let run):
            FilesCard(line: words.line, files: view.runs[run].files)
        case .queued(let run):
            Text(view.runs[run].prompt.text)
                .padding(.horizontal, 14)
                .padding(.vertical, 9)
                .overlay {
                    RoundedRectangle(cornerRadius: UserMessage.radius, style: .continuous)
                        .strokeBorder(Palette.muted, style: StrokeStyle(lineWidth: 1, dash: [4]))
                }
                .padding(.leading, UserMessage.inset)
                .frame(maxWidth: .infinity, alignment: .trailing)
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

/// Markdown read inline, as a line of the chat shows it.
func markdown(_ text: String) -> AttributedString {
    let options = AttributedString.MarkdownParsingOptions(
        interpretedSyntax: .inlineOnlyPreservingWhitespace
    )
    return (try? AttributedString(markdown: text, options: options)) ?? AttributedString(text)
}

/// The person's message: a bubble on the trailing side that leaves room on the leading one, the
/// names of the files sent with it above its words.
struct UserMessage: View {
    let item: Item

    /// How round a message's bubble is.
    static let radius: CGFloat = 18
    /// The room a bubble leaves on the leading side, so it never runs the full width.
    static let inset: CGFloat = 56

    var body: some View {
        if case .userMessage(let text, let attachments) = item.body {
            VStack(alignment: .trailing, spacing: 6) {
                ForEach(attachments, id: \.self) { attachment in
                    Label(
                        attachment.name,
                        systemImage: attachment.mime.hasPrefix("image/") ? "photo" : "paperclip"
                    )
                    .font(.caption)
                    .foregroundStyle(Palette.muted)
                }
                if !text.isEmpty {
                    Text(markdown(text))
                        .textSelection(.enabled)
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 9)
            .background(Palette.bubble, in: .rect(cornerRadius: Self.radius, style: .continuous))
            .padding(.leading, Self.inset)
            .frame(maxWidth: .infinity, alignment: .trailing)
        }
    }
}
