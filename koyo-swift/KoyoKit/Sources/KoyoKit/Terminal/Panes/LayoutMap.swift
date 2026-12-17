import SwiftUI

/// Reads `scroll.mapped` in its own view body so fading `LayoutMap` in and out never invalidates
/// `PaneNavigator`; `LayoutMap` itself keeps static slots and its Liquid Glass card outside the
/// 120 Hz `scroll.page` read, which only `LayoutMapIndicator` observes.
struct LayoutMapOverlay<Pane: Hashable>: View {
    let layout: PaneLayout<Pane>
    let glyph: (Pane) -> String?
    let scroll: PaneScroll

    var body: some View {
        if scroll.mapped {
            LayoutMap(layout: layout, glyph: glyph, scroll: scroll)
                .transition(.opacity)
        }
    }
}

/// The tab's layout drawn to scale on a small Liquid Glass card at the top right: every pane slot
/// in muted grey, with a blue highlight that slides and resizes continuously with `scroll.page`,
/// and over them the symbol `glyph` gives a slot, if it gives it one.
struct LayoutMap<Pane: Hashable>: View {
    let layout: PaneLayout<Pane>
    let glyph: (Pane) -> String?
    let scroll: PaneScroll

    private static var size: CGSize { CGSize(width: 96, height: 51) }
    private static var outerCorner: CGFloat { 12 }
    private static var innerCorner: CGFloat { 4.5 }
    private static var inset: CGFloat { 4.5 }
    private static var gap: CGFloat { 3 }

    var body: some View {
        let room = CGRect(origin: .zero, size: Self.size).insetBy(dx: Self.inset, dy: Self.inset)
        let frames = layout.frames(in: room)
        let slots = frames.map { Self.slotRect($0.frame) }
        ZStack(alignment: .topLeading) {
            ForEach(Array(slots.enumerated()), id: \.offset) { _, rect in
                RoundedRectangle(cornerRadius: Self.innerCorner, style: .continuous)
                    .fill(.gray.opacity(0.42))
                    .frame(width: rect.width, height: rect.height)
                    .offset(x: rect.minX, y: rect.minY)
            }
            LayoutMapIndicator(slots: slots, corner: Self.innerCorner, scroll: scroll)
            ForEach(Array(zip(frames, slots).enumerated()), id: \.offset) { _, slot in
                if let symbol = glyph(slot.0.pane) {
                    Image(systemName: symbol)
                        .font(Metrics.Info.mapGlyph)
                        .foregroundStyle(.white)
                        .position(x: slot.1.midX, y: slot.1.midY)
                }
            }
        }
        .frame(width: Self.size.width, height: Self.size.height, alignment: .topLeading)
        .glassEffect(.regular, in: .rect(cornerRadius: Self.outerCorner, style: .continuous))
        .accessibilityHidden(true)
    }

    private static func slotRect(_ frame: CGRect) -> CGRect {
        let half = gap / 2
        return CGRect(
            x: frame.minX + half,
            y: frame.minY + half,
            width: max(frame.width - gap, 2),
            height: max(frame.height - gap, 2)
        )
    }
}

/// The moving blue highlight inside `LayoutMap`: the sole observer of `scroll.page` so 120 Hz
/// horizontal swipes move only this pill without re-evaluating static slots or Liquid Glass chrome.
private struct LayoutMapIndicator: View {
    let slots: [CGRect]
    let corner: CGFloat
    let scroll: PaneScroll

    var body: some View {
        if let active = indicatorRect {
            RoundedRectangle(cornerRadius: corner, style: .continuous)
                .fill(Color.blue)
                .frame(width: active.width, height: active.height)
                .offset(x: active.minX, y: active.minY)
        }
    }

    private var indicatorRect: CGRect? {
        guard let segment = PaneScroll.segment(at: scroll.page, count: slots.count) else {
            return nil
        }
        let from = slots[segment.low]
        let to = slots[segment.high]
        let fraction = segment.fraction
        return CGRect(
            x: from.minX + (to.minX - from.minX) * fraction,
            y: from.minY + (to.minY - from.minY) * fraction,
            width: from.width + (to.width - from.width) * fraction,
            height: from.height + (to.height - from.height) * fraction
        )
    }
}
