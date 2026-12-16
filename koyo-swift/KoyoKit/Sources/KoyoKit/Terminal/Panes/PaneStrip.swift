import KoyoPhone
import KoyoWire
import SwiftUI

/// The pane strip of a tab of a Mac's layout, at the bottom of its page where the page's `+`
/// is: while the tab has more than one pane, a glass capsule of a glyph for each, what it holds,
/// the one shown on a lighter pill, each jumping to its pane; and beside it the glass `+`, which
/// pops out a centered menu above it to split the pane shown with a new terminal or chat.
struct PaneStrip: View {
    let panes: [PaneInfo]
    let host: DeviceKey
    @Binding var current: UInt64
    let split: (SessionKind) -> Void
    @Environment(Phone.self) private var phone

    var body: some View {
        HStack(spacing: 8) {
            if panes.count > 1 {
                HStack(spacing: 2) {
                    ForEach(Array(panes.enumerated()), id: \.element.pane) { at, info in
                        Button {
                            current = info.pane
                        } label: {
                            PaneGlyph(
                                kind: info.kind,
                                provider: info.provider(on: host, of: phone),
                                monochrome: true
                            )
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
            PlusPicker(
                accessibilityLabel: Words.splitPane,
                accessibilityID: "split-pane",
                pick: split
            )
        }
        .buttonStyle(.plain)
        .foregroundStyle(.primary)
    }
}

/// The glass `+` button shared by split tabs and standalone pages: pops out a Liquid Glass menu
/// centered directly above the button to create or split a terminal or chat.
struct PlusPicker: View {
    let accessibilityLabel: String
    let accessibilityID: String
    var disabled = false
    let pick: (SessionKind) -> Void
    @State private var open = false

    var body: some View {
        Button {
            open = true
        } label: {
            Image(systemName: "plus")
                .font(Metrics.Keys.plusGlyph)
                .frame(width: Metrics.Keys.plus.width, height: Metrics.Keys.plus.height)
                .glassCapsule(interactive: true)
        }
        .buttonStyle(.plain)
        .foregroundStyle(.primary)
        .disabled(disabled)
        .accessibilityLabel(accessibilityLabel)
        .accessibilityIdentifier(accessibilityID)
        .popover(isPresented: $open, attachmentAnchor: .rect(.bounds), arrowEdge: .bottom) {
            VStack(alignment: .leading, spacing: 0) {
                Button {
                    open = false
                    pick(.terminal)
                } label: {
                    PopoverRow(
                        glyph: PopoverGlyph(symbol: SessionKind.terminal.symbol),
                        title: Text(Words.makeTerminal)
                    )
                }
                Button {
                    open = false
                    pick(.chat)
                } label: {
                    PopoverRow(
                        glyph: PopoverGlyph(symbol: SessionKind.chat.symbol),
                        title: Text(Words.makeChat)
                    )
                }
            }
            .popoverList()
            .presentationCompactAdaptation(.popover)
        }
    }
}

/// What a pane holds, as its glyph on the strip or card says it: a provider mark for chats and
/// CLI chats, a terminal's prompt `>_`, or a symbol for other panes.
struct PaneGlyph: View {
    let kind: PaneKind
    var provider: Provider?
    var monochrome = false
    var size: CGFloat = 13

    var body: some View {
        if let provider {
            ProviderMark(provider: provider, size: size, monochrome: monochrome)
        } else {
            switch kind {
            case .terminal:
                Text(">_")
                    .font(.system(size: 11, weight: .semibold, design: .monospaced))
            case .chat:
                ProviderMark(provider: .claude, size: size, monochrome: monochrome)
            case .browser, .editor, .viewer, .desktop, .device, .launcher:
                Image(systemName: kind.symbol)
                    .font(.system(size: 11, weight: .semibold))
            }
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
