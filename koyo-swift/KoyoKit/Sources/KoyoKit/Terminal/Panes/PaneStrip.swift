import KoyoWire
import SwiftUI

/// The pane strip of a tab of a Mac's layout, at the bottom of its page where the page's `+`
/// is: while the tab has more than one pane, a glass capsule of a glyph for each, what it holds,
/// the one shown on a lighter pill, each jumping to its pane; and beside it the glass `+`, which
/// splits the pane shown, a new terminal beside it at a touch, and held, a new chat.
struct PaneStrip: View {
    let panes: [PaneInfo]
    @Binding var current: UInt64
    let split: (SessionKind) -> Void

    var body: some View {
        HStack(spacing: 8) {
            if panes.count > 1 {
                HStack(spacing: 2) {
                    ForEach(Array(panes.enumerated()), id: \.element.pane) { at, info in
                        Button {
                            current = info.pane
                        } label: {
                            PaneGlyph(kind: info.kind)
                                .frame(width: 30, height: 24)
                                .background {
                                    if info.pane == current {
                                        Capsule().fill(.primary.opacity(0.2))
                                    }
                                }
                        }
                        .accessibilityLabel(Words.pane(at + 1, of: panes.count))
                        .accessibilityAddTraits(info.pane == current ? .isSelected : [])
                    }
                }
                .padding(3)
                .glassCapsule()
            }
            Menu {
                Button(Words.paneKind(.chat), systemImage: SessionKind.chat.symbol) {
                    split(.chat)
                }
            } label: {
                Image(systemName: "plus")
                    .font(Metrics.Keys.plusGlyph)
                    .frame(width: Metrics.Keys.plus.width, height: Metrics.Keys.plus.height)
                    .glassCapsule(interactive: true)
            } primaryAction: {
                split(.terminal)
            }
            .accessibilityLabel(Words.splitPane)
            .accessibilityIdentifier("split-pane")
        }
        .buttonStyle(.plain)
        .foregroundStyle(.primary)
    }
}

/// What a pane holds, as its glyph on the strip says it: a terminal's prompt, `>_`, or a symbol.
struct PaneGlyph: View {
    let kind: PaneKind

    var body: some View {
        switch kind {
        case .terminal:
            Text(">_")
                .font(.system(size: 11, weight: .semibold, design: .monospaced))
        case .chat, .browser, .editor, .viewer, .desktop, .device, .launcher:
            Image(systemName: kind.symbol)
                .font(.system(size: 11, weight: .semibold))
        }
    }
}

extension PaneKind {
    /// The symbol a pane holding it is drawn with: a chat as a session's menu draws one, the rest
    /// as what they are on the Mac.
    var symbol: String {
        switch self {
        case .terminal: SessionKind.terminal.symbol
        case .chat: SessionKind.chat.symbol
        case .browser: "globe"
        case .editor: "chevron.left.forwardslash.chevron.right"
        case .viewer: "doc.text"
        case .desktop: "macwindow"
        case .device: "iphone"
        case .launcher: "square.grid.2x2"
        }
    }
}
