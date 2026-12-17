import Observation
import SwiftUI

/// Live horizontal scroll page and map visibility for `PaneNavigator`, isolated in its own
/// `@Observable` box so 120Hz scroll updates and map show/fade transitions redraw only
/// `LayoutMapOverlay` and never re-evaluate mounted pane views.
@MainActor
@Observable
final class PaneScroll {
    var page: CGFloat
    var mapped = false
    @ObservationIgnored var swiping = false

    init(page: CGFloat) {
        self.page = page
    }
}

/// A tab's panes one at a time, full screen, as the tab's layout orders them: swiped left and
/// right a page at a time, the pane strip (`PaneStrip`) jumping to one; and while swiping or
/// splitting, the layout's map at the top right with a continuously interpolated active pane
/// highlight matching the live scroll progress. `current` only updates once scrolling settles so
/// active-pane attach/resize never thrashes mid-swipe.
struct PaneNavigator<Pane: Hashable & Sendable, Content: View>: View {
    let layout: PaneLayout<Pane>
    @Binding var current: Pane
    var mapTopInset: CGFloat = 8
    var onSwiping: (Bool) -> Void = { _ in }
    @ViewBuilder let content: (Pane, Bool) -> Content

    @State private var position: ScrollPosition
    @State private var scroll: PaneScroll
    @State private var visibleRange: ClosedRange<Int>
    @State private var fading: Task<Void, Never>?

    /// How long the map stays visible after scrolling or switching settles.
    private static var shown: Duration { .milliseconds(1400) }

    init(
        layout: PaneLayout<Pane>,
        current: Binding<Pane>,
        mapTopInset: CGFloat = 8,
        onSwiping: @escaping (Bool) -> Void = { _ in },
        @ViewBuilder content: @escaping (Pane, Bool) -> Content
    ) {
        self.layout = layout
        _current = current
        self.mapTopInset = mapTopInset
        self.onSwiping = onSwiping
        self.content = content
        _position = State(initialValue: ScrollPosition(id: current.wrappedValue))
        let initial = layout.panes.firstIndex(of: current.wrappedValue) ?? 0
        _scroll = State(initialValue: PaneScroll(page: CGFloat(initial)))
        _visibleRange = State(initialValue: initial...initial)
    }

    var body: some View {
        let panes = layout.panes
        ScrollView(.horizontal) {
            HStack(spacing: 0) {
                ForEach(Array(panes.enumerated()), id: \.element) { index, pane in
                    content(pane, visibleRange.contains(index))
                        .containerRelativeFrame(.horizontal)
                }
            }
            .scrollTargetLayout()
        }
        .scrollTargetBehavior(.paging)
        .scrollPosition($position)
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        .onScrollGeometryChange(for: CGSize.self, of: \.containerSize) { _, _ in
            position.scrollTo(id: current)
        }
        .onScrollGeometryChange(for: CGFloat.self) { geo in
            let width = geo.containerSize.width
            guard panes.count > 1, width > 0 else {
                return CGFloat(panes.firstIndex(of: current) ?? 0)
            }
            return geo.contentOffset.x / width
        } action: { _, now in
            guard panes.count > 1 else { return }
            scroll.page = now
            let last = panes.count - 1
            let clamped = now.clamped(to: 0...CGFloat(last))
            let range = Int(floor(clamped))...Int(ceil(clamped))
            if range != visibleRange { visibleRange = range }
        }
        .onScrollPhaseChange { oldPhase, newPhase, context in
            if newPhase != .idle {
                if panes.count > 1 {
                    setSwiping(true)
                    showMap(fadingAfter: false)
                }
                return
            }
            setSwiping(false)
            guard oldPhase != .idle else { return }
            if panes.count > 1 { scheduleFade() }
            let width = context.geometry.containerSize.width
            guard width > 0, !panes.isEmpty else { return }
            let index = Int((context.geometry.contentOffset.x / width).rounded())
                .clamped(to: 0...(panes.count - 1))
            scroll.page = CGFloat(index)
            visibleRange = index...index
            let landed = panes[index]
            if landed != current { current = landed }
        }
        .onDisappear { setSwiping(false) }
        .overlay(alignment: .topTrailing) {
            if panes.count > 1 {
                LayoutMapOverlay(layout: layout, scroll: scroll)
                    .padding(.top, mapTopInset)
                    .padding(.trailing, 14)
            }
        }
        .onChange(of: current) { _, shown in
            if let index = panes.firstIndex(of: shown) {
                visibleRange =
                    min(visibleRange.lowerBound, index)...max(visibleRange.upperBound, index)
            }
            scrollToCurrent(shown)
            if panes.count > 1 { showMap(fadingAfter: true) }
        }
        .onChange(of: panes.count) { oldCount, newCount in
            if let index = panes.firstIndex(of: current) {
                visibleRange = index...index
                scroll.page = CGFloat(index)
            }
            if newCount > 1, newCount != oldCount { showMap(fadingAfter: true) }
            scrollToCurrent(current)
        }
    }

    private func setSwiping(_ now: Bool) {
        guard now != scroll.swiping else { return }
        scroll.swiping = now
        onSwiping(now)
    }

    private func scrollToCurrent(_ target: Pane) {
        guard position.viewID(type: Pane.self) != target else { return }
        withAnimation(.spring(duration: 0.32, bounce: 0)) {
            position.scrollTo(id: target)
        }
    }

    private func showMap(fadingAfter: Bool) {
        fading?.cancel()
        fading = nil
        if !scroll.mapped {
            withAnimation(.easeOut(duration: 0.14)) { scroll.mapped = true }
        }
        if fadingAfter { scheduleFade() }
    }

    private func scheduleFade() {
        fading?.cancel()
        fading = Task {
            try? await Task.sleep(for: Self.shown)
            guard !Task.isCancelled else { return }
            withAnimation(.easeIn(duration: 0.28)) { scroll.mapped = false }
        }
    }
}

/// Reads `scroll.mapped` in its own view body so fading `LayoutMap` in and out never invalidates
/// `PaneNavigator`; `LayoutMap` itself keeps static slots and its Liquid Glass card outside the
/// 120 Hz `scroll.page` read, which only `LayoutMapIndicator` observes.
private struct LayoutMapOverlay<Pane: Hashable>: View {
    let layout: PaneLayout<Pane>
    let scroll: PaneScroll

    var body: some View {
        if scroll.mapped {
            LayoutMap(layout: layout, scroll: scroll)
                .transition(.opacity)
        }
    }
}

/// The tab's layout drawn to scale on a small Liquid Glass card at the top right: every pane slot
/// in muted grey, with a blue highlight that slides and resizes continuously with `scroll.page`.
struct LayoutMap<Pane: Hashable>: View {
    let layout: PaneLayout<Pane>
    let scroll: PaneScroll

    private static var size: CGSize { CGSize(width: 76, height: 51) }
    private static var outerCorner: CGFloat { 12 }
    private static var innerCorner: CGFloat { 4.5 }
    private static var inset: CGFloat { 4.5 }
    private static var gap: CGFloat { 3 }

    var body: some View {
        let room = CGRect(origin: .zero, size: Self.size).insetBy(dx: Self.inset, dy: Self.inset)
        let slots = layout.frames(in: room).map { Self.slotRect($0.frame) }
        ZStack(alignment: .topLeading) {
            ForEach(Array(slots.enumerated()), id: \.offset) { _, rect in
                RoundedRectangle(cornerRadius: Self.innerCorner, style: .continuous)
                    .fill(.gray.opacity(0.42))
                    .frame(width: rect.width, height: rect.height)
                    .offset(x: rect.minX, y: rect.minY)
            }
            LayoutMapIndicator(slots: slots, corner: Self.innerCorner, scroll: scroll)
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
        guard !slots.isEmpty else { return nil }
        let clamped = scroll.page.clamped(to: 0...CGFloat(slots.count - 1))
        let low = Int(floor(clamped))
        let high = min(low + 1, slots.count - 1)
        let progress = clamped - CGFloat(low)
        let from = slots[low]
        let to = slots[high]
        return CGRect(
            x: from.minX + (to.minX - from.minX) * progress,
            y: from.minY + (to.minY - from.minY) * progress,
            width: from.width + (to.width - from.width) * progress,
            height: from.height + (to.height - from.height) * progress
        )
    }
}
