import SwiftUI

/// A tab's panes one at a time, full screen, as the tab's layout orders them: swiped left and
/// right a page at a time; under them, while there's more than one, the pane strip, a glyph for
/// each that jumps to it and a `+` that splits the pane showing; and on every change the layout's
/// map at the top right, which fades after a second.
struct PaneNavigator<Pane: Hashable, Content: View>: View {
    let layout: PaneLayout<Pane>
    @Binding var current: Pane
    let split: () -> Void
    @ViewBuilder let content: (Pane) -> Content
    @State private var mapped = false
    @State private var fading: Task<Void, Never>?

    /// How long the map stays after a change.
    private static var shown: Duration { .seconds(1) }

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
        .scrollPosition(id: Binding(get: { current }, set: { if let pane = $0 { current = pane } }))
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        .overlay(alignment: .topTrailing) {
            if mapped {
                LayoutMap(layout: layout, current: current)
                    .padding(.trailing, 12)
                    .transition(.opacity)
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if layout.panes.count > 1 {
                PaneStrip(panes: layout.panes, current: $current, split: split)
                    .padding(.bottom, 6)
            }
        }
        .onChange(of: current) {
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

/// The pane strip: a glass capsule of a terminal's glyph for each pane, the one showing on a
/// lighter pill, each jumping to its pane; and beside it a glass `+` that splits the pane
/// showing.
struct PaneStrip<Pane: Hashable>: View {
    let panes: [Pane]
    @Binding var current: Pane
    let split: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            HStack(spacing: 2) {
                ForEach(Array(panes.enumerated()), id: \.element) { at, pane in
                    Button {
                        current = pane
                    } label: {
                        Text(">_")
                            .font(.system(size: 11, weight: .semibold, design: .monospaced))
                            .frame(width: 30, height: 24)
                            .background {
                                if pane == current {
                                    Capsule().fill(.white.opacity(0.22))
                                }
                            }
                    }
                    .accessibilityLabel(Words.pane(at + 1, of: panes.count))
                    .accessibilityAddTraits(pane == current ? .isSelected : [])
                }
            }
            .padding(3)
            .glassCapsule()
            Button(action: split) {
                Image(systemName: "plus")
                    .font(.footnote.weight(.semibold))
                    .glassCircle(side: 30)
            }
            .accessibilityLabel(Words.splitPane)
        }
        .buttonStyle(.plain)
        .foregroundStyle(.primary)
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

/// What's said once a pane is closed, at the top, on a glass capsule: that it's closed, and a
/// button that brings it back.
struct PaneClosedToast: View {
    let undo: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            Text(Words.paneClosed)
                .font(.subheadline.weight(.medium))
            Button(action: undo) {
                Image(systemName: "arrow.uturn.backward")
                    .font(.footnote.weight(.semibold))
                    .glassCircle(side: 28)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Words.undo)
        }
        .padding(.leading, 16)
        .padding(.trailing, 6)
        .frame(height: 40)
        .glassEffect(.regular, in: .capsule)
    }
}
