import KoyoWire
import SwiftUI

/// One item of work as the Mac draws it (`chat/work.rs`): its mark, by the kind of tool it was,
/// and its line, quiet and small, a thought's in italics, red where it failed, what an edit
/// added and removed beside it; and under it as much of what it gave back as the verbosity
/// chose, `shows`. A touch on its line opens it on all of it, or closes all of it to its line,
/// when it has anything to show.
struct WorkLine: View {
    let item: Item
    /// What it did, as the core says it.
    let line: String
    let shows: Shows
    /// Whether a person turned it from what the verbosity chose.
    @State private var turned = false

    /// How much of it shows now: what's chosen, unless a person touched it, which takes it from
    /// there to all of it, or from all of it to its line.
    private var showing: Shows {
        guard turned else { return shows }
        return shows == .all ? .line : .all
    }

    var body: some View {
        let opens = Self.hasDetails(item)
        let open = opens && showing != .line
        VStack(alignment: .leading, spacing: 6) {
            Button {
                withAnimation(.snappy) { turned.toggle() }
            } label: {
                head(open: open, opens: opens)
            }
            .buttonStyle(.plain)
            .disabled(!opens)
            .accessibilityAddTraits(open ? .isSelected : [])
            .accessibilityIdentifier("work-\(item.id)")
            if open {
                WorkDetails(item: item, shows: showing) {
                    withAnimation(.snappy) { turned.toggle() }
                }
                .padding(.leading, Metrics.Chat.workIndent)
            }
        }
    }

    /// Its line: its mark, what it did, an edit's counts, whether it was declined, and an arrow
    /// that says whether it's open, where it opens.
    private func head(open: Bool, opens: Bool) -> some View {
        let thought: Bool = if case .reasoning = item.body { true } else { false }
        return HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: Self.symbol(of: item))
                .font(Metrics.Chat.workMark)
                .frame(width: Metrics.Chat.workMarkWidth)
                .accessibilityHidden(true)
            FittedTitle(
                title: thought && open ? Words.thought : line,
                titleStyle: AnyShapeStyle(item.status == .failed ? Palette.failed : Palette.muted)
            )
            .italic(thought)
            if case .tool(let tool) = item.body, let patch = tool.patch {
                ChangeCounts(hunks: patch)
            }
            if item.status == .declined {
                Text(Words.declined).font(.caption)
            }
            if opens {
                Image(systemName: open ? "chevron.down" : "chevron.right")
                    .font(.caption2.weight(.semibold))
                    .accessibilityHidden(true)
            }
        }
        .font(Metrics.Chat.work)
        .foregroundStyle(item.status == .failed ? Palette.failed : Palette.muted)
        .contentShape(.rect)
    }

    /// Whether `item` has anything to show under its line: what a tool printed or changed, an
    /// MCP tool's call, a thought's words, a list of to-dos.
    static func hasDetails(_ item: Item) -> Bool {
        switch item.body {
        case .tool(let tool):
            let said = tool.output.map {
                !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            }
            return said == true || tool.patch?.isEmpty == false
        case .reasoning(let text):
            return !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        case .todos:
            return true
        default:
            return false
        }
    }

    /// The mark of `item`'s kind, as the Mac marks a tool's family (`tool_mark`), a thought and
    /// a list of to-dos.
    static func symbol(of item: Item) -> String {
        switch item.body {
        case .tool(let tool):
            switch tool.family {
            case "command": "apple.terminal"
            case "read": "doc.text"
            case "edit": "square.and.pencil"
            case "search": "magnifyingglass"
            case "web": "globe"
            case "mcp": "powerplug"
            case "agent": "person.2"
            case "todo": "checklist"
            case "skill": "sparkles"
            default: "wrench.adjustable"
            }
        case .reasoning: "brain"
        case .todos: "checklist"
        default: "wrench.adjustable"
        }
    }
}

/// How many lines a change added and removed, in green and red, as the Mac counts them beside
/// an edit's line; nothing for a change of none.
struct ChangeCounts: View {
    let hunks: [ItemBody.Hunk]

    var body: some View {
        let lines = hunks.flatMap(\.lines)
        let added = lines.count { $0.hasPrefix("+") }
        let removed = lines.count { $0.hasPrefix("-") }
        if added + removed > 0 {
            HStack(spacing: 4) {
                Text("+\(added)").foregroundStyle(Palette.added)
                Text("\u{2212}\(removed)").foregroundStyle(Palette.removed)
            }
            .font(.caption.monospacedDigit())
            .fixedSize()
        }
    }
}
