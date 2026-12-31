import KoyoPhone
import KoyoWire
import SwiftUI

/// What takes the composer's place in a subagent's chat (`chat/subagent_bar.rs`): shows its
/// provider, title, running status, Stop while working, and Open parent to return to the chat
/// that started it.
struct SubagentBar: View {
    @Environment(\.palette) private var palette
    let session: ChatSession
    let onOpenParent: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            ProviderMark(provider: session.thread?.provider, size: 22)
            VStack(alignment: .leading, spacing: 2) {
                Text(Words.chatTitle(session.thread?.title ?? ""))
                    .font(.subheadline.weight(.medium))
                    .lineLimit(1)
                Text(subtitle)
                    .font(.caption)
                    .foregroundStyle(palette.muted)
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if session.isWorking {
                Button(Words.stop) {
                    Task { await session.stop() }
                }
                .font(.caption.weight(.semibold))
                .foregroundStyle(palette.failed)
                .buttonStyle(.glass)
            }
            Button("Open parent", action: onOpenParent)
                .font(.caption.weight(.semibold))
                .buttonStyle(.glass)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 12)
        .card(cornerRadius: 18)
        .padding(.horizontal, Metrics.Chat.timelineHorizontal)
        .padding(.bottom, 8)
    }

    private var subtitle: String {
        var parts = ["Runs on its own"]
        if let model = session.thread?.model, !model.isEmpty {
            parts.append(model)
        }
        return parts.joined(separator: " · ")
    }
}
