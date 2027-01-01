import KoyoWire
import SwiftUI

/// The spaces the list swipes between, matching the Mac sidebar foot's sliding carousel
/// (`shell/sidebar/foot.rs`): always stays inline on the home bar between Settings and the usage
/// button. When all spaces fit, every dot renders at full size; when more spaces exist than fit, a
/// sliding window follows the active space with smaller, softer edge peek dots carrying aggregated
/// off-screen activity. Dragging across the capsule scrubs smoothly across spaces with haptics.
struct SpaceMarks: View {
    /// A space as its mark says it: which it is, its name, and what goes on in it.
    struct Mark: Equatable {
        let id: Directory.Page.Key
        let name: String?
        let activity: Activity
    }

    /// Visible slice and spacing computed for a bar of a given width.
    struct Window: Equatable {
        let range: Range<Int>
        let hasBefore: Bool
        let hasAfter: Bool
        let apart: CGFloat
    }

    let marks: [Mark]
    let shown: Directory.Page.Key?
    /// Shows the space of the key given, as a swipe to it would.
    let show: (Directory.Page.Key) -> Void
    /// Available horizontal room for the carousel; nil renders all marks at loose spacing.
    var availableWidth: CGFloat?

    /// Returns a copy configured as an inline carousel sized for `wide` between `beside` buttons.
    func carousel(in wide: CGFloat, beside: CGFloat = Metrics.Home.barButton) -> SpaceMarks {
        var configured = self
        configured.availableWidth = Self.room(in: wide, beside: beside)
        return configured
    }

    /// Computes the visible carousel window for a bar `wide` wide beside `beside`-wide buttons.
    func window(in wide: CGFloat, beside: CGFloat = Metrics.Home.barButton) -> Window {
        computeWindow(in: Self.room(in: wide, beside: beside))
    }

    private static func room(in wide: CGFloat, beside: CGFloat) -> CGFloat {
        let side = Metrics.Home.barSide + beside + Metrics.Home.barGap
        return max(0, wide - 2 * side)
    }

    private static func baseWidth(slots: Int) -> CGFloat {
        2 * Metrics.SpaceMark.side + Metrics.SpaceMark.capsule
            + CGFloat(slots - 1) * Metrics.SpaceMark.dot
    }

    /// The place of the space shown among them.
    private var at: Int {
        marks.firstIndex { $0.id == shown } ?? 0
    }

    private func computeWindow(in room: CGFloat?) -> Window {
        let count = marks.count
        guard count > 0 else {
            return Window(
                range: 0..<0,
                hasBefore: false,
                hasAfter: false,
                apart: Metrics.SpaceMark.loose
            )
        }
        guard let room else {
            return Window(
                range: 0..<count,
                hasBefore: false,
                hasAfter: false,
                apart: Metrics.SpaceMark.loose
            )
        }
        let overhead =
            2 * Metrics.SpaceMark.side + Metrics.SpaceMark.capsule - Metrics.SpaceMark.dot
        let step = Metrics.SpaceMark.dot + Metrics.SpaceMark.tight
        let maxFit = room > overhead ? Int(floor((room - overhead) / step)) : 1
        let slots = min(count, max(1, maxFit))
        let drawn = Self.baseWidth(slots: slots)
        let apart = ((room - drawn) / CGFloat(slots))
            .clamped(to: Metrics.SpaceMark.tight...Metrics.SpaceMark.loose)
        if count <= slots {
            return Window(range: 0..<count, hasBefore: false, hasAfter: false, apart: apart)
        }
        let start = min(max(0, at - slots / 2), count - slots)
        let end = start + slots
        return Window(
            range: start..<end,
            hasBefore: start > 0,
            hasAfter: end < count,
            apart: apart
        )
    }

    var body: some View {
        let window = computeWindow(in: availableWidth)
        let totalWidth = capsuleWidth(for: window)
        HStack(spacing: 0) {
            ForEach(window.range, id: \.self) { index in
                let isShown = index == at
                let peekLeft = window.hasBefore && index == window.range.lowerBound
                let peekRight = window.hasAfter && index + 1 == window.range.upperBound
                let peek = !isShown && (peekLeft || peekRight)
                let activity = activityFor(
                    index: index,
                    isShown: isShown,
                    peekLeft: peekLeft,
                    peekRight: peekRight
                )
                SpaceMark(
                    shown: isShown,
                    peek: peek,
                    apart: window.apart,
                    activity: activity
                )
            }
        }
        .padding(.horizontal, Metrics.SpaceMark.side)
        .frame(height: Metrics.Home.barButton)
        .contentShape(.capsule)
        .glassCapsule(interactive: true)
        .animation(.spring(duration: Metrics.SpaceMark.stretch, bounce: 0.35), value: at)
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { drag in
                    if (window.hasBefore || window.hasAfter) && abs(drag.translation.width) > 6 {
                        go(to: scrubbedIndex(at: drag.location.x, width: totalWidth))
                    } else {
                        go(to: visibleIndex(at: drag.location.x, window: window))
                    }
                }
        )
        .sensoryFeedback(.selection, trigger: at)
        .accessibilityElement()
        .accessibilityLabel(Words.spaces)
        .accessibilityValue(spoken)
        .accessibilityAdjustableAction { direction in
            switch direction {
            case .increment: go(to: at + 1)
            case .decrement: go(to: at - 1)
            @unknown default: break
            }
        }
    }

    private func activityFor(
        index: Int,
        isShown: Bool,
        peekLeft: Bool,
        peekRight: Bool
    ) -> Activity {
        if isShown { return Activity() }
        if peekLeft { return marks[0...index].map(\.activity).together }
        if peekRight { return marks[index..<marks.count].map(\.activity).together }
        return marks[index].activity
    }

    private func capsuleWidth(for window: Window) -> CGFloat {
        let slots = window.range.count
        guard slots > 0 else { return 2 * Metrics.SpaceMark.side }
        return Self.baseWidth(slots: slots) + CGFloat(slots) * window.apart
    }

    /// The space shown and its place among them, as VoiceOver says it.
    private var spoken: String {
        let place = Words.page(at + 1, of: marks.count)
        guard let name = marks[at].name else { return place }
        return "\(name), \(place)"
    }

    /// The space index whose visible mark holds `x`.
    private func visibleIndex(at x: CGFloat, window: Window) -> Int {
        var end = Metrics.SpaceMark.side
        for index in window.range {
            end += SpaceMark.room(shown: index == at, apart: window.apart)
            if x < end { return index }
        }
        return max(window.range.lowerBound, window.range.upperBound - 1)
    }

    /// Maps a horizontal scrub across the carousel pill to `0..<marks.count`.
    private func scrubbedIndex(at x: CGFloat, width: CGFloat) -> Int {
        guard width > 0, marks.count > 1 else { return 0 }
        let fraction = (x / width).clamped(to: 0...1)
        return min(marks.count - 1, Int((fraction * CGFloat(marks.count)).rounded(.down)))
    }

    /// Shows the space at `index`, if there's one there and it isn't shown already.
    private func go(to index: Int) {
        guard marks.indices.contains(index), index != at else { return }
        show(marks[index].id)
    }
}

/// One space's mark: a capsule while its space is shown, a smaller peek dot at carousel edges,
/// else a regular dot, dimmed, with activity signs laid over it without shifting layout.
private struct SpaceMark: View {
    @Environment(\.palette) private var palette
    let shown: Bool
    let peek: Bool
    let apart: CGFloat
    let activity: Activity

    /// Horizontal touch room for a mark, kept constant across regular and peek dots so the
    /// carousel pill width stays rock-steady as the window slides.
    static func room(shown: Bool, apart: CGFloat) -> CGFloat {
        (shown ? Metrics.SpaceMark.capsule : Metrics.SpaceMark.dot) + apart
    }

    var body: some View {
        let dotSize = peek ? Metrics.SpaceMark.peekDot : Metrics.SpaceMark.dot
        Capsule()
            .fill(.primary)
            .opacity(shown ? 1 : (peek ? Metrics.SpaceMark.peek : Metrics.SpaceMark.resting))
            .animation(.easeInOut(duration: Metrics.SpaceMark.fade), value: shown)
            .animation(.easeInOut(duration: Metrics.SpaceMark.fade), value: peek)
            .frame(
                width: shown ? Metrics.SpaceMark.capsule : dotSize,
                height: dotSize
            )
            .frame(width: Self.room(shown: shown, apart: apart), height: Metrics.SpaceMark.room)
            .overlay { signs }
            .animation(.spring(duration: Metrics.SpaceMark.stretch, bounce: 0.35), value: shown)
            .animation(.spring(duration: Metrics.SpaceMark.stretch, bounce: 0.35), value: peek)
    }

    /// The spinner up and right of the mark's middle while something works, and the dot there
    /// while something waits, or as far left while the spinner's there.
    @ViewBuilder private var signs: some View {
        let raised = -Metrics.SpaceMark.signAt
        if !shown, let pace = activity.work.pace {
            Spinner(pace: pace, size: Metrics.SpaceMark.ring)
                .offset(x: Metrics.SpaceMark.signAt, y: raised)
        }
        if !shown, activity.attention != nil {
            Circle()
                .fill(palette.waiting)
                .frame(width: Metrics.SpaceMark.pill, height: Metrics.SpaceMark.pill)
                .offset(
                    x: activity.work.pace == nil
                        ? Metrics.SpaceMark.signAt : -Metrics.SpaceMark.signAt,
                    y: raised
                )
        }
    }
}
