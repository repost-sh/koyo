import KoyoPhone
import KoyoWire
import SwiftUI

/// The subagents a turn runs, on a card: each one's description, and what it's doing or did.
struct SubagentsCard: View {
    let agents: [SubagentShown]

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(Array(agents.enumerated()), id: \.offset) { _, agent in
                HStack(alignment: .firstTextBaseline, spacing: 10) {
                    Image(systemName: "person.2")
                        .foregroundStyle(Palette.muted)
                        .frame(width: 20)
                        .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(agent.agent.description)
                        if !agent.line.isEmpty {
                            Text(agent.line)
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
        .card(cornerRadius: Metrics.Chat.cardCorners)
    }
}
