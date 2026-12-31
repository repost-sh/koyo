import KoyoPhone
import KoyoWire
import SwiftUI

/// A chat's subagents: those working now, then those done with, behind a line that opens them.
struct SubagentsInfo: View {
    @Environment(\.palette) private var palette
    @Environment(Navigator.self) private var navigator: Navigator?
    let agents: [ChatInfo.Agent]
    let provider: Provider?
    var host: DeviceKey?
    @State private var previous = false

    var body: some View {
        let done = agents.filter { !$0.working }
        Section(Words.subagents) {
            ForEach(agents.filter(\.working)) { agent in
                rowButton(agent)
            }
            if !done.isEmpty {
                InfoFold(open: $previous) {
                    Text(Words.previousAgents(done.count))
                        .frame(maxWidth: .infinity, alignment: .leading)
                } under: {
                    ForEach(done) { agent in
                        rowButton(agent)
                    }
                }
                .listRowBackground(palette.card)
            }
        }
    }

    @ViewBuilder
    private func rowButton(_ agent: ChatInfo.Agent) -> some View {
        if let host, let threadId = agent.threadId {
            Button {
                navigator?.open(.chat(host, ChatRef(id: threadId, made: false)))
            } label: {
                SubagentRow(agent: agent, provider: provider, interactive: true)
            }
            .buttonStyle(.plain)
            .listRowBackground(palette.card)
        } else {
            SubagentRow(agent: agent, provider: provider, interactive: false)
        }
    }
}

/// A subagent: what it was asked to do, and under it how it's doing and for how long.
private struct SubagentRow: View {
    @Environment(\.palette) private var palette
    let agent: ChatInfo.Agent
    let provider: Provider?
    let interactive: Bool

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
                .foregroundStyle(agent.failed ? palette.failed : palette.muted)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if agent.working {
                Spinner(pace: .agent)
            } else if interactive {
                Image(systemName: "chevron.right")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(palette.muted)
            }
        }
        .accessibilityElement(children: .combine)
        .listRowBackground(palette.card)
    }
}

/// How full a chat's conversation is, red once it's about to want compacting.
struct ContextInfo: View {
    @Environment(\.palette) private var palette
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
                        .foregroundStyle(palette.muted)
                }
                ProgressView(value: Double(context.percent), total: 100)
                    .tint(context.nearlyFull ? palette.failed : palette.muted)
                    .accessibilityHidden(true)
            }
            .padding(.vertical, 4)
            .accessibilityElement(children: .combine)
            .listRowBackground(palette.card)
        }
    }
}
