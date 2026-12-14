import KoyoWire
import SwiftUI

/// What an edit changed, hunk by hunk, in a mono face on the wash code is shown on, as the Mac
/// boxes a diff (`chat/output.rs`): added lines green, removed lines red, the rest quiet; long
/// hunks scroll sideways.
struct DiffView: View {
    let hunks: [ItemBody.Hunk]

    var body: some View {
        ScrollView(.horizontal) {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(Array(hunks.enumerated()), id: \.offset) { at, hunk in
                    if at > 0 {
                        Text(
                            "@@ -\(hunk.oldStart),\(hunk.oldLines) +\(hunk.newStart),\(hunk.newLines) @@"
                        )
                        .foregroundStyle(Palette.muted)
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
        .background(Primer.wash, in: .rect(cornerRadius: 8, style: .continuous))
    }
}

/// A line of a diff, tinted by its mark.
private struct DiffLine: View {
    let line: String

    var body: some View {
        let mark = line.first
        Text(line.isEmpty ? " " : line)
            .foregroundStyle(
                mark == "+" ? Palette.added : mark == "-" ? Palette.removed : .secondary
            )
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                mark == "+"
                    ? Palette.added.opacity(0.12)
                    : mark == "-" ? Palette.removed.opacity(0.12) : .clear
            )
    }
}
