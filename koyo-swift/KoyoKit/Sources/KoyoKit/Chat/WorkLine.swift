import KoyoPhone
import KoyoWire
import SwiftUI

/// One item of work as the Mac draws it (`chat/work.rs`): its mark, by the kind of tool it was, and
/// its line, quiet and small, a thought's in italics, red where it failed, what an edit added and
/// removed beside it; and under it as much of what it gave back as the verbosity chose, as `shown`
/// says it, its pictures small until it's opened. A touch on its line opens it on all of it, or
/// closes all of it to its line, when it has anything to show.
struct WorkLine: View {
    @Environment(\.palette) private var palette
    let item: Item
    let shown: WorkShown
    let session: ChatSession
    /// Whether a person turned it from what the verbosity chose.
    @State private var turned = false
    /// Full item loaded locally from the core's replica once a collapsed row is expanded.
    @State private var loaded: Item?

    /// How much of it shows now: what's chosen, unless a person touched it, which takes it from
    /// there to all of it, or from all of it to its line.
    private var showing: Shows {
        guard turned else { return shown.shows }
        return shown.shows == .all ? .line : .all
    }

    private var activeItem: Item { loaded ?? item }

    private var needsFullItem: Bool {
        guard shown.opens, showing != .line, loaded == nil else { return false }
        if showing == .preview, shown.preview != nil { return false }
        switch item.body {
        case .tool(let tool):
            return tool.output == nil && tool.patch == nil
        case .reasoning(let text):
            return text.isEmpty
        default:
            return false
        }
    }

    var body: some View {
        let open = shown.opens && showing != .line
        let thought: Bool = if case .reasoning = item.body { true } else { false }
        let tone = item.status == .failed ? palette.failed : palette.muted
        VStack(alignment: .leading, spacing: 6) {
            WorkHead(
                open: open,
                opens: shown.opens,
                spacing: 8,
                id: "work-\(item.id)",
                turn: { turned.toggle() }
            ) {
                Image(systemName: Self.symbol(of: item))
                    .font(Metrics.Chat.workMark)
                    .frame(width: Metrics.Chat.workMarkWidth)
                    .accessibilityHidden(true)
                FittedTitle(
                    title: thought && open ? Words.thought : shown.line,
                    titleStyle: AnyShapeStyle(tone)
                )
                .italic(thought)
                if let added = shown.added, let removed = shown.removed, added + removed > 0 {
                    ChangeCounts(added: added, removed: removed)
                } else if case .tool(let tool) = item.body, let patch = tool.patch {
                    ChangeCounts(hunks: patch)
                }
                if item.status == .declined {
                    Text(Words.declined).font(.caption)
                }
            }
            .foregroundStyle(tone)
            if open {
                WorkDetails(item: activeItem, shown: shown, showing: showing) {
                    withAnimation(.snappy) { turned.toggle() }
                }
                .padding(.leading, Metrics.Chat.workIndent)
                .task(id: showing) {
                    guard needsFullItem else { return }
                    loaded = await session.item(id: item.id)
                }
            }
            Group {
                if open, showing == .all {
                    ForEach(item.pictures) { picture in
                        OpenedPicture(picture: picture, session: session)
                    }
                } else {
                    WorkPictures(pictures: item.pictures, session: session)
                }
            }
            .padding(.leading, Metrics.Chat.workIndent)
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
    @Environment(\.palette) private var palette
    let added: Int
    let removed: Int

    init(added: Int, removed: Int) {
        self.added = added
        self.removed = removed
    }

    init(hunks: [ItemBody.Hunk]) {
        let lines = hunks.flatMap(\.lines)
        added = lines.count { $0.hasPrefix("+") }
        removed = lines.count { $0.hasPrefix("-") }
    }

    var body: some View {
        if added + removed > 0 {
            HStack(spacing: 4) {
                Text("+\(added)").foregroundStyle(palette.added)
                Text("\u{2212}\(removed)").foregroundStyle(palette.removed)
            }
            .font(.caption.monospacedDigit())
            .fixedSize()
        }
    }
}
