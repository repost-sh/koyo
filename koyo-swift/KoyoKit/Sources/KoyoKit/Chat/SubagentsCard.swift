import KoyoPhone
import KoyoWire
import SwiftUI

/// The subagents a turn runs, on a card: each one's description, and what it's doing or did.
/// Tapping one that has its own thread navigates straight into its live chat on the stack.
struct SubagentsCard: View {
    @Environment(\.palette) private var palette
    @Environment(Navigator.self) private var navigator: Navigator?
    let agents: [SubagentShown]
    var provider: Provider?
    var host: DeviceKey?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(Array(agents.enumerated()), id: \.offset) { _, agent in
                if let host, let threadId = agent.agent.threadId {
                    Button {
                        navigator?.open(.chat(host, ChatRef(id: threadId, made: false)))
                    } label: {
                        row(agent, interactive: true)
                    }
                    .buttonStyle(.plain)
                } else {
                    row(agent, interactive: false)
                }
            }
        }
        .font(.callout)
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(cornerRadius: Metrics.Chat.cardCorners)
    }

    private func row(_ agent: SubagentShown, interactive: Bool) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            ProviderMark(provider: provider, size: 14)
                .frame(width: 20)
            VStack(alignment: .leading, spacing: 2) {
                Text(agent.agent.description)
                if !agent.line.isEmpty {
                    Text(agent.line)
                        .font(.caption)
                        .foregroundStyle(palette.muted)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if interactive {
                Image(systemName: "chevron.right")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(palette.muted)
            }
        }
    }
}
