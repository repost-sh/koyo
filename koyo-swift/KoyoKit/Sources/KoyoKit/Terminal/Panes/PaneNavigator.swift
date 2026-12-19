import SwiftUI

/// A tab's panes one at a time, full screen, as the tab's layout orders them: swiped left and
/// right via a native UIKit `PagingScrollView` (`isPagingEnabled = true`) that suppresses
/// `scrollRectToVisible` so a focused chat `UITextView` or keyboard resize can never yank the
/// horizontal pager back; moves the persistent `bottomBar` and `toolbar` directly via
/// `UIView.transform` in `scrollViewDidScroll` with zero SwiftUI layout or glass rebuilds during
/// swipes; and shows `LayoutMap` at the top right while swiping or switching.
struct PaneNavigator<
    Pane: Hashable & Sendable,
    Content: View,
    BottomBar: View,
    Toolbar: View
>: View {
    let layout: PaneLayout<Pane>
    @Binding var current: Pane
    var mapTopInset: CGFloat = 8
    var mapGlyph: (Pane) -> String? = { _ in nil }
    var barOffset: (Pane) -> CGFloat = { _ in 0 }
    var toolbarOffset: (Pane) -> CGFloat? = { _ in nil }
    var onSwiping: (Bool) -> Void = { _ in }
    var onLanded: (Pane) -> Void = { _ in }
    @ViewBuilder let bottomBar: (PaneScroll) -> BottomBar
    @ViewBuilder let toolbar: () -> Toolbar
    @ViewBuilder let content: (Pane, Bool) -> Content

    @State private var scroll: PaneScroll

    init(
        layout: PaneLayout<Pane>,
        current: Binding<Pane>,
        mapTopInset: CGFloat = 8,
        mapGlyph: @escaping (Pane) -> String? = { _ in nil },
        barOffset: @escaping (Pane) -> CGFloat = { _ in 0 },
        toolbarOffset: @escaping (Pane) -> CGFloat? = { _ in nil },
        onSwiping: @escaping (Bool) -> Void = { _ in },
        onLanded: @escaping (Pane) -> Void = { _ in },
        @ViewBuilder bottomBar: @escaping (PaneScroll) -> BottomBar,
        @ViewBuilder toolbar: @escaping () -> Toolbar,
        @ViewBuilder content: @escaping (Pane, Bool) -> Content
    ) {
        self.layout = layout
        _current = current
        self.mapTopInset = mapTopInset
        self.mapGlyph = mapGlyph
        self.barOffset = barOffset
        self.toolbarOffset = toolbarOffset
        self.onSwiping = onSwiping
        self.onLanded = onLanded
        self.bottomBar = bottomBar
        self.toolbar = toolbar
        self.content = content
        let initial = layout.panes.firstIndex(of: current.wrappedValue) ?? 0
        _scroll = State(initialValue: PaneScroll(page: CGFloat(initial)))
    }

    var body: some View {
        let panes = layout.panes
        PanePager(
            scroll: scroll,
            panes: panes,
            current: current,
            bottomBar: bottomBar(scroll),
            toolbar: toolbar(),
            barOffset: barOffset,
            toolbarOffset: toolbarOffset,
            content: content,
            onSwiping: onSwiping,
            onLanded: { [onLanded, current = _current] landed in
                if landed != current.wrappedValue { current.wrappedValue = landed }
                onLanded(landed)
            }
        )
        .background {
            PaneOverlayOffsetBridge(
                panes: panes,
                scroll: scroll,
                barOffset: barOffset,
                toolbarOffset: toolbarOffset
            )
        }
        .overlay(alignment: .topTrailing) {
            if panes.count > 1 {
                LayoutMapOverlay(layout: layout, glyph: mapGlyph, scroll: scroll)
                    .padding(.top, mapTopInset)
                    .padding(.trailing, 14)
            }
        }
        .onChange(of: current) { _, _ in
            if panes.count > 1 { scroll.showMap(fadingAfter: true) }
        }
        .onChange(of: panes.count) { oldCount, newCount in
            if newCount > 1, newCount != oldCount { scroll.showMap(fadingAfter: true) }
        }
    }
}

/// Evaluates `barOffset` and `toolbarOffset` in an isolated empty leaf view so a change of the
/// keyboard or composer-height state they read has the pager place its hosted overlays again,
/// without invalidating `PaneNavigator` or mounted panes. The pager reads the offsets itself as it
/// places them, so it never places them by values this view last saw.
private struct PaneOverlayOffsetBridge<Pane: Hashable & Sendable>: View {
    private struct Snapshot: Equatable {
        let bar: [CGFloat]
        let toolbar: [CGFloat?]
    }

    let panes: [Pane]
    let scroll: PaneScroll
    let barOffset: (Pane) -> CGFloat
    let toolbarOffset: (Pane) -> CGFloat?

    var body: some View {
        let snapshot = Snapshot(
            bar: panes.map(barOffset),
            toolbar: panes.map(toolbarOffset)
        )
        Color.clear
            .onChange(of: snapshot, initial: true) { _, _ in
                scroll.overlaysChanged()
            }
    }
}
