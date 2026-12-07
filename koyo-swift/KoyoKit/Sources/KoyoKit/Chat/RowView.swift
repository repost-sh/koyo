import SwiftUI

/// One row of a chat's timeline, drawn simply from what the row names in its thread and the
/// words the core sends with it, which are the Mac's (`koyo_agent_wire::words`).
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
                Text(markdown(text))
                    .textSelection(.enabled)
            }
        case .work:
            if words.lines.isEmpty {
                said(words.line, systemImage: "wrench.and.screwdriver")
            } else {
                folded(words.line, lines: words.lines)
            }
        case .subagents(let items):
            VStack(alignment: .leading, spacing: 6) {
                ForEach(Array(zip(items, words.lines)), id: \.0) { item, line in
                    if case .subagent(let agent) = view.items[item].body {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(agent.description)
                            if !line.isEmpty {
                                Text(line).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                            }
                        }
                    }
                }
            }
        case .live:
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                ProgressView()
                Text(words.line ?? "").foregroundStyle(.secondary).lineLimit(2)
            }
        case .fold:
            folded(words.line, lines: words.lines)
        case .request(_, let request, let asking):
            RequestCard(request: view.requests[request], asking: asking, words: words, session: session)
        case .compaction:
            said(words.line, systemImage: "arrow.down.right.and.arrow.up.left")
        case .notice(let item):
            let level = if case .notice(let level, _) = view.items[item].body { level } else { NoticeLevel.info }
            Label(words.line ?? "", systemImage: level == .info ? "info.circle" : "exclamationmark.triangle")
                .foregroundStyle(level == .error ? .red : .secondary)
        case .failure:
            Label(words.line ?? "", systemImage: "exclamationmark.octagon")
                .foregroundStyle(.red)
        case .stopped:
            said(words.line, systemImage: "stop.circle")
        case .files(let run):
            VStack(alignment: .leading, spacing: 2) {
                Text(words.line ?? "").foregroundStyle(.secondary)
                ForEach(view.runs[run].files, id: \.path) { change in
                    (Text(change.path) + Text("  +\(change.added)").foregroundStyle(.green)
                        + Text(" −\(change.removed)").foregroundStyle(.red))
                        .font(.callout.monospaced())
                }
            }
        case .queued(let run):
            Text(view.runs[run].prompt.text)
                .padding(10)
                .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(.secondary, style: StrokeStyle(dash: [4])))
                .frame(maxWidth: .infinity, alignment: .trailing)
        }
    }

    /// A line of the row's own, muted.
    private func said(_ line: String?, systemImage: String) -> some View {
        Label(line ?? "", systemImage: systemImage)
            .foregroundStyle(.secondary)
            .lineLimit(2)
    }

    /// Work behind its line, a line for each piece under it while it's open.
    private func folded(_ line: String?, lines: [String]) -> some View {
        DisclosureGroup(line ?? "") {
            VStack(alignment: .leading, spacing: 4) {
                ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                    Text(line).lineLimit(2)
                }
            }
        }
        .foregroundStyle(.secondary)
    }
}

/// Markdown read inline, as a line of the chat shows it.
func markdown(_ text: String) -> AttributedString {
    let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
    return (try? AttributedString(markdown: text, options: options)) ?? AttributedString(text)
}

/// The person's message, on the trailing side, with the names of the files sent with it.
private struct UserMessage: View {
    let item: Item

    var body: some View {
        if case .userMessage(let text, let attachments) = item.body {
            VStack(alignment: .trailing, spacing: 6) {
                if !text.isEmpty {
                    Text(text)
                        .textSelection(.enabled)
                }
                ForEach(attachments, id: \.self) { attachment in
                    Label(attachment.name, systemImage: "paperclip")
                        .font(.caption)
                }
            }
            .padding(10)
            .background(.tint.opacity(0.15), in: .rect(cornerRadius: 14))
            .frame(maxWidth: .infinity, alignment: .trailing)
        }
    }
}
