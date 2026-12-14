import SwiftUI

/// An agent's work, folded into a compact card as the Mac folds it (`chat/work.rs`): its line,
/// what it did in all, behind a chevron; opened, a line for each step, marked by its kind, and
/// under an edit what it changed. A card of a single step is that step's line alone.
struct WorkCard: View {
    struct Step: Identifiable {
        let id: String
        let line: String
        /// The item it's of, where the row names it; a settled run's fold names none.
        let item: Item?
    }

    let line: String?
    let steps: [Step]
    @State private var open = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if steps.isEmpty {
                StepLine(line: line ?? "", symbol: "wrench.and.screwdriver")
            } else {
                Button {
                    withAnimation(.snappy) { open.toggle() }
                } label: {
                    HStack(spacing: 10) {
                        Image(systemName: "square.stack.3d.up")
                            .frame(width: 20)
                            .accessibilityHidden(true)
                        Text(line ?? "")
                        Spacer(minLength: 8)
                        Image(systemName: "chevron.right")
                            .font(.caption.weight(.semibold))
                            .rotationEffect(.degrees(open ? 90 : 0))
                            .accessibilityHidden(true)
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(open ? .isSelected : [])
                if open {
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(steps) { step in
                            StepLine(
                                line: step.line,
                                symbol: step.item.map(Self.symbol) ?? "smallcircle.filled.circle"
                            )
                            if case .tool(let tool) = step.item?.body, let patch = tool.patch,
                                !patch.isEmpty
                            {
                                DiffView(hunks: patch)
                            }
                        }
                    }
                    .padding(.top, 10)
                }
            }
        }
        .font(.callout)
        .foregroundStyle(Palette.muted)
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .card(cornerRadius: 14)
    }

    /// The mark of a step of `item`'s kind, as the Mac marks a tool's family (`tool_icon`).
    static func symbol(of item: Item) -> String {
        switch item.body {
        case .tool(let tool):
            switch tool.family {
            case "command": "apple.terminal"
            case "read": "doc.text"
            case "edit": "pencil.line"
            case "search": "magnifyingglass"
            case "web": "globe"
            case "mcp": "powerplug"
            case "agent": "person.2"
            case "todo": "checklist"
            case "skill": "sparkles"
            default: "wrench.and.screwdriver"
            }
        case .reasoning: "lightbulb"
        case .todos: "checklist"
        case .subagent: "person.2"
        default: "smallcircle.filled.circle"
        }
    }
}

/// A step's line, its mark before it.
private struct StepLine: View {
    let line: String
    let symbol: String

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: symbol)
                .frame(width: 20)
                .accessibilityHidden(true)
            Text(line)
        }
    }
}

/// What an edit changed, hunk by hunk, in a mono face on a dark card: added lines green, removed
/// lines red, the rest quiet; long hunks scroll sideways.
struct DiffView: View {
    let hunks: [ItemBody.Hunk]

    var body: some View {
        ScrollView(.horizontal) {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(Array(hunks.enumerated()), id: \.offset) { at, hunk in
                    if at > 0 {
                        Text(
                            "@@ -\(hunk.oldStart),\(hunk.oldLines) +\(hunk.newStart),\(hunk.newLines) @@"
                        )
                        .foregroundStyle(Palette.muted)
                        .padding(.vertical, 4)
                    }
                    ForEach(Array(hunk.lines.enumerated()), id: \.offset) { _, line in
                        DiffLine(line: line)
                    }
                }
            }
            .font(.caption.monospaced())
            .padding(10)
        }
        .scrollIndicators(.hidden)
        .background(Palette.terminalCard, in: .rect(cornerRadius: 10, style: .continuous))
        .environment(\.colorScheme, .dark)
    }
}

/// A line of a diff, tinted by its mark.
private struct DiffLine: View {
    let line: String

    var body: some View {
        let mark = line.first
        Text(line.isEmpty ? " " : line)
            .foregroundStyle(
                mark == "+" ? Palette.added : mark == "-" ? Palette.removed : .secondary
            )
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                mark == "+"
                    ? Palette.added.opacity(0.12)
                    : mark == "-" ? Palette.removed.opacity(0.12) : .clear
            )
    }
}

/// The files a run changed, on a card: its line, then each file's path in a mono face with the
/// lines it added in green and removed in red.
struct FilesCard: View {
    let line: String?
    let files: [FileChange]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(line ?? "", systemImage: "doc.on.doc")
                .foregroundStyle(Palette.muted)
            ForEach(files, id: \.path) { change in
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    FittedTitle(title: change.path)
                        .font(.callout.monospaced())
                    Spacer(minLength: 8)
                    Text("+\(change.added)").foregroundStyle(Palette.added)
                    Text("\u{2212}\(change.removed)").foregroundStyle(Palette.removed)
                }
                .font(.callout.monospacedDigit())
                .accessibilityElement(children: .combine)
            }
        }
        .font(.callout)
        .padding(12)
        .card(cornerRadius: 14)
    }
}

/// The subagents a turn runs, on a card: each one's description, and what it's doing or did.
struct SubagentsCard: View {
    let agents: [(ItemBody.Subagent, String)]

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(Array(agents.enumerated()), id: \.offset) { _, agent in
                HStack(alignment: .firstTextBaseline, spacing: 10) {
                    Image(systemName: "person.2")
                        .foregroundStyle(Palette.muted)
                        .frame(width: 20)
                        .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(agent.0.description)
                        if !agent.1.isEmpty {
                            Text(agent.1)
                                .font(.caption)
                                .foregroundStyle(Palette.muted)
                        }
                    }
                }
            }
        }
        .font(.callout)
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(cornerRadius: 14)
    }
}
