import KoyoWire
import SwiftUI

/// What an item of work gave back, under its line, as the Mac shows it (`chat/work.rs`): a
/// thought's words in italics; a tool's diff, or what it printed, all of it or a few lines with
/// a word that opens the rest, `more`; how a command that failed ended; a list of to-dos, each
/// marked by how far it got.
struct WorkDetails: View {
    let item: Item
    let shows: Shows
    let more: () -> Void

    var body: some View {
        switch item.body {
        case .reasoning(let text):
            Text(text.trimmingCharacters(in: .whitespacesAndNewlines))
                .italic()
                .font(Metrics.Chat.work)
                .foregroundStyle(Palette.muted)
                .textSelection(.enabled)
        case .tool(let tool):
            VStack(alignment: .leading, spacing: 4) {
                if let patch = tool.patch, !patch.isEmpty {
                    DiffView(hunks: patch)
                } else if let output = tool.output,
                    !output.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                {
                    printed(output, last: tool.family == "command")
                }
                if let code = tool.exitCode, code != 0 {
                    Text(Words.exited(code))
                        .font(.caption)
                        .foregroundStyle(Palette.failed)
                }
            }
        case .todos(let todos):
            VStack(alignment: .leading, spacing: 3) {
                ForEach(Array(todos.enumerated()), id: \.offset) { _, todo in
                    TodoLine(todo: todo)
                }
            }
            .font(Metrics.Chat.work)
        default:
            EmptyView()
        }
    }

    /// What a tool printed: all of it, or a few lines and a word that opens the rest, above
    /// them for a command, whose last lines show, and under them for any other tool's first.
    @ViewBuilder
    private func printed(_ output: String, last: Bool) -> some View {
        if shows == .preview, let preview = OutputPreview(output, last: last) {
            let opens = Button(Words.moreLines(preview.hidden), action: more)
                .font(.caption)
                .foregroundStyle(Palette.muted)
                .buttonStyle(.plain)
            if last { opens }
            OutputBlock(text: preview.kept)
            if !last { opens }
        } else {
            OutputBlock(text: output)
        }
    }
}

/// A few lines of what a tool gave back, as the Mac shows them until it's opened: a command's
/// last, which say how it went, or any other tool's first; and how many lines that leaves out.
struct OutputPreview: Equatable {
    let kept: String
    let hidden: Int

    /// How many lines show.
    static let lines = 4

    /// The lines of `output` that show, its `last` ones or its first; nil when all of it shows,
    /// as it does when no more than one line would be left out.
    init?(_ output: String, last: Bool) {
        var trimmed = output
        while trimmed.last?.isWhitespace == true { trimmed.removeLast() }
        let lines = trimmed.split(separator: "\n", omittingEmptySubsequences: false)
        hidden = lines.count - Self.lines
        guard hidden > 1 else { return nil }
        kept = (last ? lines.suffix(Self.lines) : lines.prefix(Self.lines)).joined(separator: "\n")
    }
}

/// What a tool printed, in a small mono face on the wash code is shown on, as tall as it is up
/// to a height past which it scrolls.
struct OutputBlock: View {
    let text: String

    var body: some View {
        ScrollView([.vertical, .horizontal]) {
            Text(text)
                .font(.caption.monospaced())
                .foregroundStyle(Palette.muted)
                .textSelection(.enabled)
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize)
        .frame(maxHeight: Metrics.Chat.outputHeight)
        .fixedSize(horizontal: false, vertical: true)
        .background(Primer.wash, in: .rect(cornerRadius: 8, style: .continuous))
    }
}

/// A to-do as the Mac lists it: done, under way, or not started, by its mark.
private struct TodoLine: View {
    let todo: ItemBody.Todo

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: mark)
                .font(Metrics.Chat.workMark)
                .frame(width: Metrics.Chat.workMarkWidth)
                .accessibilityHidden(true)
            Text(todo.text)
        }
        .foregroundStyle(
            todo.status == .inProgress ? AnyShapeStyle(.primary) : AnyShapeStyle(Palette.muted)
        )
    }

    private var mark: String {
        switch todo.status {
        case .completed: "checkmark.circle"
        case .inProgress: "circle.dashed"
        case .pending: "circle"
        }
    }
}
