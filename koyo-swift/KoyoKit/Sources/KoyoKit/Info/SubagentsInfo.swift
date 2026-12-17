import KoyoWire
import SwiftUI

/// A chat's subagents: those working now, then those done with, behind a line that opens them.
struct SubagentsInfo: View {
    let agents: [ChatInfo.Agent]
    let provider: Provider?
    @State private var previous = false

    var body: some View {
        let done = agents.filter { !$0.working }
        Section(Words.subagents) {
            ForEach(agents.filter(\.working)) { SubagentRow(agent: $0, provider: provider) }
            if !done.isEmpty {
                InfoFold(open: $previous) {
                    Text(Words.previousAgents(done.count))
                        .frame(maxWidth: .infinity, alignment: .leading)
                } under: {
                    ForEach(done) { SubagentRow(agent: $0, provider: provider) }
                }
                .listRowBackground(Palette.card)
            }
        }
    }
}

/// A subagent: what it was asked to do, and under it how it's doing and for how long.
private struct SubagentRow: View {
    let agent: ChatInfo.Agent
    let provider: Provider?

    var body: some View {
        HStack(spacing: Metrics.Info.markGap) {
            ProviderMark(provider: provider, size: Metrics.Info.mark)
            VStack(alignment: .leading, spacing: 2) {
                Text(agent.description)
                HStack(spacing: 4) {
                    Text(agent.says)
                    if let timed = agent.timed {
                        Elapsed(timed: timed) { Words.taken(seconds: Int($0)) }
                    }
                }
                .font(.footnote)
                .foregroundStyle(agent.failed ? Palette.failed : Palette.muted)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if agent.working {
                Spinner(pace: .agent)
            }
        }
        .accessibilityElement(children: .combine)
        .listRowBackground(Palette.card)
    }
}

/// How full a chat's conversation is, red once it's about to want compacting.
struct ContextInfo: View {
    let context: ChatInfo.Context

    var body: some View {
        Section {
            VStack(spacing: Metrics.Info.markGap) {
                HStack(alignment: .firstTextBaseline) {
                    Text(Words.context)
                    Spacer()
                    Text(context.says)
                        .font(.subheadline)
                        .monospacedDigit()
                        .foregroundStyle(Palette.muted)
                }
                ProgressView(value: Double(context.percent), total: 100)
                    .tint(context.nearlyFull ? Palette.failed : Palette.muted)
                    .accessibilityHidden(true)
            }
            .padding(.vertical, 4)
            .accessibilityElement(children: .combine)
            .listRowBackground(Palette.card)
        }
    }
}
