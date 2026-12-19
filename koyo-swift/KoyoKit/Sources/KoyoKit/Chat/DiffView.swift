import KoyoWire
import SwiftUI

/// What an edit changed, hunk by hunk, in a mono face on the wash code is shown on, as the Mac
/// boxes a diff (`chat/output.rs`): added lines green, removed lines red, the rest quiet; long
/// hunks scroll sideways.
struct DiffView: View {
    @Environment(\.palette) private var palette
    let hunks: [ItemBody.Hunk]

    var body: some View {
        ScrollView(.horizontal) {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(Array(hunks.enumerated()), id: \.offset) { at, hunk in
                    if at > 0 {
                        Text(
                            "@@ -\(hunk.oldStart),\(hunk.oldLines) +\(hunk.newStart),\(hunk.newLines) @@"
                        )
                        .foregroundStyle(palette.muted)
                        .padding(.vertical, 4)
                    }
                    ForEach(Array(hunk.lines.enumerated()), id: \.offset) { _, line in
                        DiffLine(line: line)
                    }
                }
            }
            .font(.caption.monospaced())
            .padding(10)
        }
        .scrollIndicators(.hidden)
        .background(palette.codeWash, in: .rect(cornerRadius: 8, style: .continuous))
    }
}

/// A line of a diff, tinted by its mark.
private struct DiffLine: View {
    @Environment(\.palette) private var palette
    let line: String

    var body: some View {
        let mark = line.first
        Text(line.isEmpty ? " " : line)
            .foregroundStyle(
                mark == "+" ? palette.added : mark == "-" ? palette.removed : .secondary
            )
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                mark == "+"
                    ? palette.added.opacity(0.12)
                    : mark == "-" ? palette.removed.opacity(0.12) : .clear
            )
    }
}
