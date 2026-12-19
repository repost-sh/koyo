import KoyoWire
import SwiftUI

/// How far the plan of a chat's task has come: its share and a bar of it, green once every phase
/// is over; then its phases, each opening at a touch to what it covers and its sub-steps. What's
/// under way is open until a person closes it. Under them, what the agent says it's doing, or why
/// nothing runs.
struct PlanInfo: View {
    @Environment(\.palette) private var palette
    let plan: Plan
    /// Whether the chat works now, without which nothing runs a step the plan says runs.
    let working: Bool
    /// What a person opened or closed, by its step's id: it holds over what a step's status opens.
    @State private var opened: [String: Bool] = [:]

    var body: some View {
        Section {
            PlanHead(plan: plan)
            ForEach(plan.phases) { phase in
                line(phase.step, count: phase.count, steps: phase.steps)
            }
        } header: {
            Text(Words.progress)
        } footer: {
            PlanFoot(plan: plan)
        }
        .listRowBackground(palette.card)
    }

    @ViewBuilder
    private func line(_ step: Plan.Step, count: String?, steps: [Plan.Step]) -> some View {
        let line = PlanLine(step: step, count: count, part: false, working: working)
        if steps.isEmpty, step.detail == nil {
            line
        } else {
            InfoFold(open: opens(step)) {
                line
            } under: {
                if let detail = step.detail {
                    PlanDetail(says: detail)
                        .listRowSeparator(steps.isEmpty ? .automatic : .hidden, edges: .bottom)
                }
                ForEach(steps) { part in
                    partLine(part)
                        .listRowSeparator(
                            part.id == steps.last?.id ? .automatic : .hidden,
                            edges: .bottom
                        )
                }
            }
        }
    }

    /// A sub-step's line, which opens in place to what it covers.
    @ViewBuilder
    private func partLine(_ step: Plan.Step) -> some View {
        let line = PlanLine(step: step, count: nil, part: true, working: working)
        Group {
            if let detail = step.detail {
                FoldButton(open: opens(step), detail: detail) { line }
            } else {
                line
            }
        }
        .padding(.leading, Metrics.Info.mark + Metrics.Info.markGap)
    }

    private func opens(_ step: Plan.Step) -> Binding<Bool> {
        Binding(
            get: { opened[step.id] ?? step.open },
            set: { opened[step.id] = $0 }
        )
    }
}

/// The share of the plan done, large, its phases done and how long the task has gone on, over a
/// bar of the share.
private struct PlanHead: View {
    @Environment(\.palette) private var palette
    let plan: Plan

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                if let percent = plan.percent {
                    Text(percent)
                        .font(Metrics.Info.percent)
                        .contentTransition(.numericText())
                }
                Spacer()
                HStack(spacing: 4) {
                    Text(plan.count)
                    if let timed = plan.timed {
                        Elapsed(timed: timed) { "· \(Words.span($0))" }
                    }
                }
                .font(.subheadline)
                .monospacedDigit()
                .foregroundStyle(palette.muted)
            }
            ProgressView(value: plan.share ?? 0)
                .tint(plan.closed ? palette.added : .primary)
                .accessibilityHidden(true)
        }
        .padding(.vertical, 4)
        .animation(.snappy, value: plan.share)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("info-progress")
    }
}

/// A phase's line, or a sub-step's, a `part` of one: its mark, its title, whole, and its count of
/// sub-steps done and how long it took. What's under way reads as the text, the rest muted.
private struct PlanLine: View {
    @Environment(\.palette) private var palette
    let step: Plan.Step
    let count: String?
    let part: Bool
    let working: Bool

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Metrics.Info.markGap) {
            PlanMark(status: step.status, part: part, working: working)
                .frame(width: Metrics.Info.mark)
            Text(step.title)
                .font(part ? .subheadline : .body)
                .foregroundStyle(step.open ? AnyShapeStyle(.primary) : muted)
                .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: 8) {
                if let count { Text(count) }
                if let timed = step.timed { Elapsed(timed: timed, words: Words.span) }
            }
            .font(.footnote)
            .monospacedDigit()
            .foregroundStyle(palette.muted)
        }
        .accessibilityElement(children: .combine)
    }

    private var muted: AnyShapeStyle { AnyShapeStyle(palette.muted) }
}

/// What marks a step of each status. A running one is still while the chat doesn't work, and one
/// waiting on the person is in the colour of what waits for them.
private struct PlanMark: View {
    @Environment(\.palette) private var palette
    let status: Plan.Status
    let part: Bool
    let working: Bool

    var body: some View {
        Group {
            if status == .running, working {
                Spinner(pace: .agent)
            } else {
                Image(systemName: symbol)
                    .font(part ? Metrics.Info.stepMark : Metrics.Info.phaseMark)
                    .foregroundStyle(color)
                    .contentTransition(.symbolEffect(.replace))
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Words.status(status, working: working))
    }

    private var symbol: String {
        switch status {
        case .pending: "circle"
        case .running: "pause.circle"
        case .done: "checkmark.circle.fill"
        case .blocked: "exclamationmark.circle.fill"
        case .skipped: "minus.circle"
        }
    }

    private var color: Color {
        switch status {
        case .done: palette.added
        case .blocked: palette.waiting
        case .pending, .running, .skipped: palette.muted
        }
    }
}

/// What a step covers, under its line.
struct PlanDetail: View {
    @Environment(\.palette) private var palette
    let says: String

    var body: some View {
        Text(says)
            .font(.footnote)
            .foregroundStyle(palette.muted)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.leading, Metrics.Info.mark + Metrics.Info.markGap)
    }
}

/// What the agent says it's doing while the chat works, and, once the plan has gone unchanged long
/// enough to doubt, since when; or, while the chat is at rest with work open, why nothing runs.
private struct PlanFoot: View {
    @Environment(\.palette) private var palette
    let plan: Plan

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if let note = plan.note {
                Text(note.says)
                    .foregroundStyle(note.kind == .waiting ? palette.waiting : palette.muted)
            }
            if let doubted = plan.doubted {
                TimelineView(.periodic(from: doubted.updated, by: 60)) { context in
                    if context.date >= doubted.at {
                        Text(Words.planLastUpdated(context.date.timeIntervalSince(doubted.updated)))
                            .foregroundStyle(palette.working)
                    }
                }
            }
        }
    }
}
