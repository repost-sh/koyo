import KoyoWire
import SwiftUI

/// A pane of a Mac's layout that the phone doesn't draw live (browser, editor, viewer, desktop,
/// device, launcher): its glyph, its title, and under them a page's address or file's path, else
/// what kind of pane it is on the Mac.
struct PaneCard: View {
    let info: PaneInfo

    var body: some View {
        VStack(spacing: 12) {
            PaneGlyph(kind: info.kind, size: 28)
                .font(.title2)
                .imageScale(.large)
                .foregroundStyle(Palette.muted)
            Text(info.title)
                .font(.headline)
                .multilineTextAlignment(.center)
            Text(detail)
                .font(.subheadline)
                .foregroundStyle(Palette.muted)
                .multilineTextAlignment(.center)
                .lineLimit(3)
        }
        .padding(Metrics.Page.side * 2)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Palette.canvas)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("pane-\(info.pane)")
    }

    private var detail: String {
        info.url ?? info.file ?? "\(Words.paneKind(info.kind)) · \(Words.shownOnTheMac)"
    }
}
