import KoyoPhone
import KoyoWire
import SwiftUI

/// A sheet rendering a structured Markdown artifact written by the chat's agent, with a direct
/// approval action when the agent requested feedback before proceeding.
struct ArtifactSheet: View {
    @Environment(\.palette) private var palette
    @Environment(\.dismiss) private var dismiss
    let artifact: Artifact
    let session: ChatSession
    @State private var sending = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if let summary = artifact.summary, !summary.isEmpty {
                        Text(summary)
                            .font(.subheadline)
                            .foregroundStyle(palette.muted)
                            .padding(12)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(palette.card)
                            .clipShape(RoundedRectangle(cornerRadius: 10))
                    }
                    if let content = artifact.content, !content.isEmpty {
                        MarkdownView(text: content)
                            .equatable()
                    } else {
                        Text(artifact.path)
                            .font(.footnote.monospaced())
                            .foregroundStyle(palette.muted)
                    }
                }
                .padding(.horizontal, Metrics.Chat.timelineHorizontal)
                .padding(.vertical, 16)
            }
            .background(palette.chat)
            .navigationTitle(artifact.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(Words.done) { dismiss() }
                }
                if artifact.requestFeedback {
                    ToolbarItem(placement: .bottomBar) {
                        Button {
                            guard !sending else { return }
                            sending = true
                            Task {
                                let sent = await session.send("Approved. Proceed.", files: [])
                                sending = false
                                if sent { dismiss() }
                            }
                        } label: {
                            Text("Approve and Proceed")
                                .font(.body.weight(.semibold))
                                .foregroundStyle(palette.onAccent)
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(palette.accent)
                        .disabled(sending)
                    }
                }
            }
        }
    }
}
