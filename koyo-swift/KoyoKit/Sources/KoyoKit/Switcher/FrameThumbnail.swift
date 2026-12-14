import SwiftUI
import UIKit

/// A terminal's last screen on this phone, drawn as its page draws it, by the same renderer: in
/// the page's font and size, on the terminal's own background, its grid, whoever leads it,
/// scaled so its width fills the width it's given, the one rule every card follows. A card that
/// scales it down further says how much with `terminalZoom`, and its glyphs are drawn for that.
struct FrameThumbnail: UIViewRepresentable {
    let frame: TerminalFrame
    let fontSize: Double
    @Environment(\.terminalZoom) private var zoom

    func makeUIView(context: Context) -> ThumbnailView {
        ThumbnailView(frame: frame, pointSize: fontSize)
    }

    func updateUIView(_ view: ThumbnailView, context: Context) {
        view.zoom = zoom
        view.show(frame)
    }
}

final class ThumbnailView: TerminalCanvas {
    init(frame: TerminalFrame, pointSize: Double) {
        let size = UIFontMetrics(forTextStyle: .body).scaledValue(for: pointSize)
        super.init(pointSize: size, fit: .width)
        isUserInteractionEnabled = false
        show(frame)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }
}
