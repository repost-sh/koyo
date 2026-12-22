import KoyoPhone
import KoyoWire
import SwiftUI

/// The strip of a session's tab, floating persistently at the bottom of `TabPanes`: a glass capsule
/// of a glyph for each of its panes and, at the far right, its info's, with a lighter pill that
/// slides continuously with `scroll.page` across the slots without rebuilding the strip; and beside
/// it the glass `+`, which pops out a centered menu above it to open a new terminal, in the tab's
/// terminal group when it has one, or a new chat right after the pane shown (`PaneKeeper.add`).
struct PaneStrip: View {
    fileprivate static let slotWidth: CGFloat = 30
    fileprivate static let slotHeight: CGFloat = 24
    fileprivate static let slotGap: CGFloat = 2
    private static let capsuleInset: CGFloat = 3

    /// Height reserved for the floating strip so pane content clears it without overlapping.
    static let height: CGFloat = slotHeight + 2 * capsuleInset

    let tab: SessionTab
    @Binding var current: TabPage
    let scroll: PaneScroll
    /// What the `+` does; nil while there's no worktree to open a session in.
    let split: ((SessionKind) -> Void)?
    @Environment(Phone.self) private var phone

    var body: some View {
        let panes = tab.panes
        HStack(spacing: 8) {
            HStack(spacing: Self.slotGap) {
                ForEach(Array(panes.enumerated()), id: \.element) { at, pane in
                    slot(.pane(pane), called: Words.pane(at + 1, of: panes.count)) {
                        if let info = tab.info(pane) {
                            PaneGlyph(
                                kind: info.kind,
                                provider: info.provider(on: tab.host, of: phone),
                                monochrome: true
                            )
                        }
                    }
                }
                slot(.info, called: Words.info) {
                    Image(systemName: TabPage.infoSymbol)
                        .font(Metrics.Info.stripGlyph)
                }
                .accessibilityIdentifier("show-info")
            }
            .background(alignment: .leading) {
                PaneStripHighlight(count: panes.count + 1, scroll: scroll)
            }
            .padding(Self.capsuleInset)
            .glassCapsule()
            PlusPicker(
                accessibilityLabel: Words.newSession,
                accessibilityID: "new-session",
                disabled: split == nil
            ) { kind in split?(kind) }
        }
        .buttonStyle(.plain)
        .foregroundStyle(.primary)
    }

    private func slot(
        _ page: TabPage,
        called name: String,
        @ViewBuilder glyph: () -> some View
    ) -> some View {
        Button {
            current = page
        } label: {
            glyph()
                .frame(width: Self.slotWidth, height: Self.slotHeight)
                .contentShape(.capsule)
        }
        .accessibilityLabel(name)
        .accessibilityAddTraits(page == current ? .isSelected : [])
    }
}

/// The sliding selection pill inside `PaneStrip`: the sole observer of `scroll.page` inside the
/// strip so 120 Hz horizontal swipes move only this capsule on the GPU without rebuilding glyphs
/// or Liquid Glass chrome.
private struct PaneStripHighlight: View {
    let count: Int
    let scroll: PaneScroll

    var body: some View {
        let clamped = scroll.page.clamped(to: 0...CGFloat(max(0, count - 1)))
        Capsule()
            .fill(.primary.opacity(0.2))
            .frame(width: PaneStrip.slotWidth, height: PaneStrip.slotHeight)
            .offset(x: clamped * (PaneStrip.slotWidth + PaneStrip.slotGap))
    }
}

/// The glass keyboard trigger button retained for terminal panes if an explicit show-keyboard
/// control is needed again later.
struct KeyboardButton: View {
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: "keyboard")
                .font(Metrics.Keys.plusGlyph)
                .frame(width: Metrics.Keys.plus.width, height: Metrics.Keys.plus.height)
                .glassCapsule(interactive: true)
        }
        .buttonStyle(.plain)
        .foregroundStyle(.primary)
        .accessibilityLabel(Words.showKeyboard)
        .accessibilityIdentifier("show-keyboard")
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
