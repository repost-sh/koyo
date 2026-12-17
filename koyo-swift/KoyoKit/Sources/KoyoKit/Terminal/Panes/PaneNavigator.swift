import SwiftUI

/// A tab's panes one at a time, full screen, as the tab's layout orders them: swiped left and
/// right via a native UIKit `PagingScrollView` (`isPagingEnabled = true`) that suppresses
/// `scrollRectToVisible` so a focused chat `UITextView` or keyboard resize can never yank the
/// horizontal pager back; moves the persistent `bottomBar` directly via `UIView.transform` in
/// `scrollViewDidScroll` with zero SwiftUI layout or glass rebuilds during swipes; and shows
/// `LayoutMap` at the top right while swiping or switching.
struct PaneNavigator<Pane: Hashable & Sendable, Content: View, BottomBar: View>: View {
    let layout: PaneLayout<Pane>
    @Binding var current: Pane
    var mapTopInset: CGFloat = 8
    var barOffset: (Pane) -> CGFloat = { _ in 0 }
    var onSwiping: (Bool) -> Void = { _ in }
    var onLanded: (Pane) -> Void = { _ in }
    @ViewBuilder let bottomBar: (PaneScroll) -> BottomBar
    @ViewBuilder let content: (Pane, Bool) -> Content

    @State private var scroll: PaneScroll

    init(
        layout: PaneLayout<Pane>,
        current: Binding<Pane>,
        mapTopInset: CGFloat = 8,
        barOffset: @escaping (Pane) -> CGFloat = { _ in 0 },
        onSwiping: @escaping (Bool) -> Void = { _ in },
        onLanded: @escaping (Pane) -> Void = { _ in },
        @ViewBuilder bottomBar: @escaping (PaneScroll) -> BottomBar,
        @ViewBuilder content: @escaping (Pane, Bool) -> Content
    ) {
        self.layout = layout
        _current = current
        self.mapTopInset = mapTopInset
        self.barOffset = barOffset
        self.onSwiping = onSwiping
        self.onLanded = onLanded
        self.bottomBar = bottomBar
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
            content: content,
            onSwiping: onSwiping,
            onLanded: { [onLanded, current = _current] landed in
                if landed != current.wrappedValue { current.wrappedValue = landed }
                onLanded(landed)
            }
        )
        .background {
            PaneBarOffsetBridge(panes: panes, scroll: scroll, barOffset: barOffset)
        }
        .overlay(alignment: .topTrailing) {
            if panes.count > 1 {
                LayoutMapOverlay(layout: layout, scroll: scroll)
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

/// Evaluates `barOffset` in an isolated empty leaf view so observing keyboard or composer-height
/// state repositions `barHost.view.transform` directly without invalidating `PaneNavigator` or
/// mounted panes.
private struct PaneBarOffsetBridge<Pane: Hashable & Sendable>: View {
    let panes: [Pane]
    let scroll: PaneScroll
    let barOffset: (Pane) -> CGFloat

    var body: some View {
        let offsets = panes.map(barOffset)
        Color.clear
            .onChange(of: offsets, initial: true) { _, now in
                scroll.updateBarOffsets(now)
            }
    }
}
