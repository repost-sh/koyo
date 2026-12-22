import KoyoPhone
import KoyoWire
import SwiftUI

/// The strip of a session's tab, floating persistently at the bottom of `TabPanes`: a glass capsule
/// of a glyph for each of its panes and, at the far right, its info's, with a lighter pill that
/// slides continuously with `scroll.page` across the slots without rebuilding the strip, and that a
/// finger lifts into a lens and takes across them, the pages sliding by as it goes, each it comes
/// to felt and named over the strip (`PaneLens`); and beside it the glass `+`, which pops out a
/// centered menu above it to open a new terminal, in the tab's terminal group when it has one, or a
/// new chat right after the pane shown (`PaneKeeper.add`).
struct PaneStrip: View {
    fileprivate static let slotWidth: CGFloat = 30
    fileprivate static let slotHeight: CGFloat = 24
    fileprivate static let slotGap: CGFloat = 2
    fileprivate static let slotStep: CGFloat = slotWidth + slotGap
    /// How far up from the strip a finger goes for the pages to go back where they were.
    private static let away: CGFloat = 96
    /// How far a tap may stray.
    private static let stray: CGFloat = 8
    private static let capsuleInset: CGFloat = 3

    /// Height reserved for the floating strip so pane content clears it without overlapping.
    static let height: CGFloat = slotHeight + 2 * capsuleInset

    let tab: SessionTab
    @Binding var current: TabPage
    let scroll: PaneScroll
    /// What the `+` does; nil while there's no worktree to open a session in.
    let split: ((SessionKind) -> Void)?
    @Environment(Phone.self) private var phone
    /// Where the finger on it came down.
    @State private var start = CGPoint.zero

    var body: some View {
        let panes = tab.panes
        HStack(spacing: 8) {
            HStack(spacing: Self.slotGap) {
                ForEach(Array(panes.enumerated()), id: \.element) { at, pane in
                    slot(.pane(pane), at: at, called: Words.pane(at + 1, of: panes.count)) {
                        if let info = tab.info(pane) {
                            PaneGlyph(
                                kind: info.kind,
                                provider: info.provider(on: tab.host, of: phone),
                                monochrome: true
                            )
                        }
                    }
                }
                slot(.info, at: panes.count, called: Words.info) {
                    Image(systemName: TabPage.infoSymbol)
                        .font(Metrics.Info.stripGlyph)
                }
                .accessibilityIdentifier("show-info")
            }
            .background(alignment: .leading) {
                PaneStripPill(scroll: scroll)
            }
            .padding(Self.capsuleInset)
            .glassCapsule()
            .overlay(alignment: .top) {
                PaneLensName(lens: scroll.lens, names: names)
            }
            .contentShape(.capsule)
            .gesture(LensGesture { state, at in touched(state, at) })
            PlusPicker(
                accessibilityLabel: Words.newSession,
                accessibilityID: "new-session",
                disabled: split == nil
            ) { kind in split?(kind) }
        }
        .foregroundStyle(.primary)
    }

    private func slot(
        _ page: TabPage,
        at place: Int,
        called name: String,
        @ViewBuilder glyph: () -> some View
    ) -> some View {
        glyph()
            .modifier(UnderLens(lens: scroll.lens, place: CGFloat(place)))
            .frame(width: Self.slotWidth, height: Self.slotHeight)
            .accessibilityElement()
            .accessibilityLabel(name)
            .accessibilityAddTraits(page == current ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction { current = page }
    }

    /// The pages the pager slides, in its order, a place along the strip each.
    private var pages: [TabPage] { tab.layout.withInfo.panes }

    /// What each page is called while the lens is on it: its session's title and where it works.
    private func names(_ place: Int) -> (title: String, place: String)? {
        guard pages.indices.contains(place) else { return nil }
        guard let pane = pages[place].pane else { return (Words.info, "") }
        let session = tab.session(pane).flatMap { Session.open($0, on: phone) }
        return (session?.title ?? tab.info(pane)?.title ?? "", session?.place ?? "")
    }

    /// A finger on the strip, at `at` in it.
    private func touched(_ state: UIGestureRecognizer.State, _ at: CGPoint) {
        let lens = scroll.lens
        let page = ((at.x - Self.capsuleInset - Self.slotWidth / 2) / Self.slotStep)
            .clamped(to: 0...CGFloat(pages.count - 1))
        switch state {
        case .began:
            start = at
            lens.press(at: page, showing: scroll.page)
        case .changed:
            let gone = hypot(at.x - start.x, at.y - start.y)
            lens.move(to: page, away: at.y < -Self.away, dragged: gone > Self.stray)
        case .ended:
            if let tapped = lens.release() { current = pages[tapped] }
        default:
            lens.cancel()
        }
    }
}

/// A finger on the strip from the moment it's down, wherever it goes, until it lifts or is taken
/// away, and where it is in the strip.
private struct LensGesture: UIGestureRecognizerRepresentable {
    let touched: (UIGestureRecognizer.State, CGPoint) -> Void

    func makeUIGestureRecognizer(context: Context) -> UILongPressGestureRecognizer {
        let press = UILongPressGestureRecognizer()
        press.minimumPressDuration = 0
        press.allowableMovement = .greatestFiniteMagnitude
        return press
    }

    func handleUIGestureRecognizerAction(
        _ recognizer: UILongPressGestureRecognizer,
        context: Context
    ) {
        touched(recognizer.state, context.converter.localLocation)
    }
}

/// A glyph of the strip as the lens goes over it: larger the nearer the lens is and the further
/// it's lifted.
private struct UnderLens: ViewModifier {
    let lens: PaneLens
    let place: CGFloat

    func body(content: Content) -> some View {
        let near = max(0, 1 - abs(lens.place - place)) * lens.lift
        content.scaleEffect(1 + 0.45 * near)
    }
}

/// The selection pill inside `PaneStrip`: the sole observer of `scroll.page` and of the lens's place
/// inside the strip, so 120 Hz swipes move only this on the GPU without rebuilding glyphs or the
/// strip's glass. It's where the pager is; lifted, it's a lens of clear glass where the finger is,
/// larger than its slot and past the strip's edges, drawn out the way it goes and back as it slows.
private struct PaneStripPill: View {
    /// The lens at its largest.
    private static let lifted = CGSize(width: 48, height: 44)

    let scroll: PaneScroll

    var body: some View {
        let lens = scroll.lens
        let up = lens.lift.clamped(to: 0...1)
        let slot = CGSize(width: PaneStrip.slotWidth, height: PaneStrip.slotHeight)
        ZStack {
            Capsule()
                .fill(.primary.opacity(0.2 * (1 - up)))
            if lens.lift > 0.01 {
                let drawn = min(abs(lens.speed) * 0.018, 0.28)
                let wide = slot.width + (Self.lifted.width - slot.width) * lens.lift
                let tall = slot.height + (Self.lifted.height - slot.height) * lens.lift
                Capsule()
                    .fill(.clear)
                    .frame(width: Self.lifted.width, height: Self.lifted.height)
                    .glassEffect(.clear, in: .capsule)
                    .scaleEffect(
                        x: wide / Self.lifted.width * (1 + drawn),
                        y: tall / Self.lifted.height * (1 - drawn * 0.55)
                    )
                    .opacity(Double(min(1, lens.lift * 2)))
            }
        }
        .frame(width: slot.width, height: slot.height)
        .offset(x: (scroll.page + (lens.place - scroll.page) * up) * PaneStrip.slotStep)
        .allowsHitTesting(false)
    }
}

/// The name of the page the lens is on, on glass over the strip, clear of the finger: a tab of
/// terminals is a row of the same glyph. Each page it comes to is felt, and being let go on another.
private struct PaneLensName: View {
    let lens: PaneLens
    let names: (Int) -> (title: String, place: String)?

    var body: some View {
        ZStack {
            if let page = lens.hovered, let name = names(page) {
                FittedTitle(title: name.title, place: name.place)
                    .font(.subheadline.weight(.semibold))
                    .id(page)
                    .transition(.opacity)
                    .padding(.horizontal, 16)
                    .frame(height: 36)
                    .glassCapsule()
                    .transition(.scale(scale: 0.8, anchor: .bottom).combined(with: .opacity))
            }
        }
        .animation(.snappy(duration: 0.2), value: lens.hovered)
        .sensoryFeedback(.selection, trigger: lens.hovered) { _, page in page != nil }
        .sensoryFeedback(.impact(flexibility: .soft), trigger: lens.landings)
        .frame(width: 280)
        .offset(y: -58)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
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
