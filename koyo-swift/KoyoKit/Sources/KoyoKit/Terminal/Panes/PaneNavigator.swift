import SwiftUI

/// A tab's panes one at a time, full screen, as the tab's layout orders them: swiped left and
/// right a page at a time, the pane strip (`PaneStrip`) jumping to one; and on every change the
/// layout's map at the top right, which fades after a second.
struct PaneNavigator<Pane: Hashable & Sendable, Content: View>: View {
    let layout: PaneLayout<Pane>
    @Binding var current: Pane
    @ViewBuilder let content: (Pane) -> Content
    /// The pane the pages stand on: the one shown, there again each time their room changes, as
    /// when they first take it; then each swiped to, and each the strip, a split or an Undo
    /// shows.
    @State private var position: ScrollPosition
    @State private var mapped = false
    @State private var fading: Task<Void, Never>?

    /// How long the map stays after a change.
    private static var shown: Duration { .seconds(1) }

    init(
        layout: PaneLayout<Pane>,
        current: Binding<Pane>,
        @ViewBuilder content: @escaping (Pane) -> Content
    ) {
        self.layout = layout
        _current = current
        self.content = content
        _position = State(initialValue: ScrollPosition(id: current.wrappedValue))
    }

    var body: some View {
        ScrollView(.horizontal) {
            LazyHStack(spacing: 0) {
                ForEach(layout.panes, id: \.self) { pane in
                    content(pane)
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
        .overlay(alignment: .topTrailing) {
            if mapped {
                LayoutMap(layout: layout, current: current)
                    .padding(.top, 8)
                    .padding(.trailing, 12)
                    .transition(.opacity)
            }
        }
        .onChange(of: position.viewID(type: Pane.self)) { _, swiped in
            if let swiped, swiped != current { current = swiped }
        }
        .onChange(of: current) { _, shown in
            if position.viewID(type: Pane.self) != shown {
                withAnimation { position.scrollTo(id: shown) }
            }
            withAnimation(.easeOut(duration: 0.15)) { mapped = true }
            fading?.cancel()
            fading = Task {
                try? await Task.sleep(for: Self.shown)
                guard !Task.isCancelled else { return }
                withAnimation(.easeIn(duration: 0.3)) { mapped = false }
            }
        }
    }
}

/// The tab's layout drawn to scale on a small glass card: the pane showing filled blue, the
/// rest grey.
struct LayoutMap<Pane: Hashable>: View {
    let layout: PaneLayout<Pane>
    let current: Pane

    private static var size: CGSize { CGSize(width: 66, height: 46) }

    var body: some View {
        let room = CGRect(origin: .zero, size: Self.size).insetBy(dx: 4, dy: 4)
        ZStack(alignment: .topLeading) {
            ForEach(Array(layout.frames(in: room).enumerated()), id: \.offset) { _, placed in
                RoundedRectangle(cornerRadius: 3, style: .continuous)
                    .fill(
                        placed.pane == current
                            ? AnyShapeStyle(Color.blue) : AnyShapeStyle(.gray.opacity(0.55))
                    )
                    .frame(
                        width: max(placed.frame.width - 3, 1),
                        height: max(placed.frame.height - 3, 1)
                    )
                    .offset(x: placed.frame.minX + 1.5, y: placed.frame.minY + 1.5)
            }
        }
        .frame(width: Self.size.width, height: Self.size.height, alignment: .topLeading)
        .glassEffect(.regular, in: .rect(cornerRadius: 10, style: .continuous))
        .accessibilityHidden(true)
    }
}
