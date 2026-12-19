import KoyoWire
import SwiftUI

/// What an item of work gave back, under its line, as the Mac shows it (`chat/work.rs`): a
/// thought's words in italics; what an MCP tool was given, once all of it shows; a tool's diff,
/// or what it printed, all of it or the few lines the core keeps of it, `shown`, with the words
/// that open the rest, `more`; how a command that failed ended; a list of to-dos, each marked by
/// how far it got. `showing` is how much of it shows.
struct WorkDetails: View {
    @Environment(\.palette) private var palette
    let item: Item
    let shown: WorkShown
    let showing: Shows
    let more: () -> Void

    var body: some View {
        switch item.body {
        case .reasoning(let text):
            Text(text.trimmingCharacters(in: .whitespacesAndNewlines))
                .italic()
                .font(Metrics.Chat.work)
                .foregroundStyle(palette.muted)
                .textSelection(.enabled)
        case .tool(let tool):
            VStack(alignment: .leading, spacing: 4) {
                if showing == .all, let call = shown.call {
                    OutputBlock(text: call)
                }
                if let patch = tool.patch, !patch.isEmpty {
                    DiffView(hunks: patch)
                } else if showing == .preview, let preview = shown.preview {
                    printedPreview(preview, last: tool.family == "command")
                } else if let output = tool.output,
                    !output.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                {
                    OutputBlock(text: output)
                }
                if let code = tool.exitCode, code != 0 {
                    Text(Words.exited(code))
                        .font(.caption)
                        .foregroundStyle(palette.failed)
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

    /// The few lines kept of what a tool printed and the words that open the rest, above them for
    /// a command, whose last lines show, and under them for any other tool's first.
    @ViewBuilder
    private func printedPreview(_ preview: OutputPreview, last: Bool) -> some View {
        let opens = Button(preview.more, action: more)
            .font(.caption)
            .foregroundStyle(palette.muted)
            .buttonStyle(.plain)
        if last { opens }
        OutputBlock(text: preview.kept)
        if !last { opens }
    }
}

/// What a tool printed, in a small mono face on the wash code is shown on, as tall as it is up
/// to a height past which it scrolls.
struct OutputBlock: View {
    @Environment(\.palette) private var palette
    let text: String

    var body: some View {
        ScrollView([.vertical, .horizontal]) {
            Text(text)
                .font(.caption.monospaced())
                .foregroundStyle(palette.muted)
                .textSelection(.enabled)
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize)
        .frame(maxHeight: Metrics.Chat.outputHeight)
        .fixedSize(horizontal: false, vertical: true)
        .background(palette.codeWash, in: .rect(cornerRadius: 8, style: .continuous))
    }
}

/// A to-do as the Mac lists it: done, under way, or not started, by its mark.
private struct TodoLine: View {
    @Environment(\.palette) private var palette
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
            todo.status == .inProgress ? AnyShapeStyle(.primary) : AnyShapeStyle(palette.muted)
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
