import KoyoPhone
import KoyoWire
import SwiftUI

/// Structured Markdown artifacts written by a chat's agent; tapping one opens `ArtifactSheet`.
struct ArtifactsInfo: View {
    @Environment(\.palette) private var palette
    let artifacts: [Artifact]
    let session: ChatSession
    @State private var selected: Artifact?

    var body: some View {
        Section("Artifacts") {
            ForEach(artifacts) { artifact in
                Button {
                    selected = artifact
                } label: {
                    HStack(spacing: Metrics.Info.markGap) {
                        Image(systemName: "doc.text.fill")
                            .foregroundStyle(
                                artifact.requestFeedback ? palette.waiting : palette.muted
                            )
                            .frame(width: Metrics.Info.mark)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(artifact.title)
                                .foregroundStyle(palette.text)
                            if let summary = artifact.summary, !summary.isEmpty {
                                Text(summary)
                                    .font(.footnote)
                                    .foregroundStyle(palette.muted)
                                    .lineLimit(2)
                            } else if artifact.requestFeedback {
                                Text("Needs review")
                                    .font(.footnote)
                                    .foregroundStyle(palette.waiting)
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        Image(systemName: "chevron.right")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(palette.muted)
                    }
                }
                .buttonStyle(.plain)
                .listRowBackground(palette.card)
            }
        }
        .sheet(item: $selected) { artifact in
            ArtifactSheet(artifact: artifact, session: session)
        }
    }
}
