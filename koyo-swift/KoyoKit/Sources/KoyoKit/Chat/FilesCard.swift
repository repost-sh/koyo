import KoyoWire
import SwiftUI

/// The files a run changed, on a card: its line, then each file's path in a mono face with the
/// lines it added in green and removed in red.
struct FilesCard: View {
    @Environment(\.palette) private var palette
    let line: String?
    let files: [FileChange]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(line ?? "", systemImage: "doc.on.doc")
                .foregroundStyle(palette.muted)
            ForEach(files, id: \.path) { change in
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    FittedTitle(title: change.path)
                        .font(.callout.monospaced())
                    Spacer(minLength: 8)
                    Text("+\(change.added)").foregroundStyle(palette.added)
                    Text("\u{2212}\(change.removed)").foregroundStyle(palette.removed)
                }
                .font(.callout.monospacedDigit())
                .accessibilityElement(children: .combine)
            }
        }
        .font(.callout)
        .padding(12)
        .card(cornerRadius: Metrics.Chat.cardCorners)
    }
}
