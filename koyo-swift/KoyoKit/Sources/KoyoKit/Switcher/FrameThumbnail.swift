import KoyoWire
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
        ThumbnailView(frame: frame, pointSize: fontSize, zoom: zoom)
    }

    func updateUIView(_ view: ThumbnailView, context: Context) {
        view.setZoom(zoom)
        view.show(frame)
    }
}

final class ThumbnailView: TerminalCanvas {
    init(frame: TerminalFrame, pointSize: Double, zoom: CGFloat = 1) {
        super.init(pointSize: Self.scaled(pointSize), fit: .width, zoom: zoom)
        isUserInteractionEnabled = false
        show(frame)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }
}
