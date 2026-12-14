import KoyoWire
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
        .card(cornerRadius: Metrics.Chat.cardCorners)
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
