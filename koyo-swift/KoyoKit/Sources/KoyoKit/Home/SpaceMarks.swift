import KoyoWire
import SwiftUI

/// The spaces the list swipes between, as the Mac's sidebar marks them at its foot
/// (`shell/sidebar/foot.rs`), a third larger as the phone draws the Mac's signs, on a capsule of
/// glass as tall as the bar's buttons, the marks closer together as there are more of them to fit
/// the bar's line (`along`): a mark for each in the text's colour, the space shown a capsule at full strength, the
/// others dots, dimmed. Switching springs the one capsule back to a dot as the next grows, a hair
/// past and settling, the strength easing. A space that isn't shown says what goes on in it, as
/// its projects would: a spinner up and right of its mark while something works, a dot while
/// something waits for the person, in the spinner's place, or up and left of the mark while the
/// spinner has that. Touched or dragged along, as the system's tab bar is, the list goes to the
/// space under the finger, with a tick for each space it comes to. VoiceOver adjusts it as it
/// does a page control.
struct SpaceMarks: View {
    /// A space as its mark says it: which it is, its name, and what goes on in it.
    struct Mark: Equatable {
        let id: Directory.Page.Key
        let name: String?
        let activity: Activity
    }

    let marks: [Mark]
    let shown: Directory.Page.Key?
    /// Shows the space of the key given, as a swipe to it would.
    let show: (Directory.Page.Key) -> Void
    /// How far apart the marks stand.
    var apart = Metrics.SpaceMark.loose

    /// The marks as they fit the middle of a bar's line on a screen `wide` wide, clear of what's
    /// at its sides, the wider of them `beside` wide: none when they'd stand closer together than
    /// they may.
    func along(_ wide: CGFloat, beside: CGFloat) -> SpaceMarks? {
        let side = Metrics.Home.barSide + beside + Metrics.Home.barGap
        let dots = CGFloat(marks.count - 1) * Metrics.SpaceMark.dot
        let drawn = 2 * Metrics.SpaceMark.side + Metrics.SpaceMark.capsule + dots
        let fitting = (wide - 2 * side - drawn) / CGFloat(marks.count)
        guard fitting >= Metrics.SpaceMark.tight else { return nil }
        var along = self
        along.apart = min(fitting, Metrics.SpaceMark.loose)
        return along
    }

    /// The place of the space shown among them.
    private var at: Int {
        marks.firstIndex { $0.id == shown } ?? 0
    }

    var body: some View {
        HStack(spacing: 0) {
            ForEach(marks.indices, id: \.self) { index in
                SpaceMark(shown: index == at, apart: apart, activity: marks[index].activity)
            }
        }
        .padding(.horizontal, Metrics.SpaceMark.side)
        .frame(height: Metrics.Home.barButton)
        .contentShape(.capsule)
        .glassCapsule(interactive: true)
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { drag in go(to: index(at: drag.location.x)) }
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

    /// The space shown and its place among them, as VoiceOver says it.
    private var spoken: String {
        let place = Words.page(at + 1, of: marks.count)
        guard let name = marks[at].name else { return place }
        return "\(name), \(place)"
    }

    /// The place of the mark whose room holds `x`, the nearest end's past either end.
    private func index(at x: CGFloat) -> Int {
        var end = Metrics.SpaceMark.side
        for index in marks.indices {
            end += SpaceMark.room(shown: index == at, apart: apart)
            if x < end { return index }
        }
        return marks.count - 1
    }

    /// Shows the space at `index`, if there's one there and it isn't shown already.
    private func go(to index: Int) {
        guard marks.indices.contains(index), index != at else { return }
        show(marks[index].id)
    }
}

/// One space's mark: a capsule while its space is shown, else a dot, dimmed, with what goes on in
/// its space laid over it, taking no room, so nothing moves as it comes and goes.
private struct SpaceMark: View {
    @Environment(\.palette) private var palette
    let shown: Bool
    let apart: CGFloat
    let activity: Activity

    /// How wide the room of a mark is that takes a touch: the mark, and as much again as it
    /// stands `apart` from the next.
    static func room(shown: Bool, apart: CGFloat) -> CGFloat {
        (shown ? Metrics.SpaceMark.capsule : Metrics.SpaceMark.dot) + apart
    }

    var body: some View {
        Capsule()
            .fill(.primary)
            .opacity(shown ? 1 : Metrics.SpaceMark.resting)
            .animation(.easeInOut(duration: Metrics.SpaceMark.fade), value: shown)
            .frame(
                width: shown ? Metrics.SpaceMark.capsule : Metrics.SpaceMark.dot,
                height: Metrics.SpaceMark.dot
            )
            .frame(width: Self.room(shown: shown, apart: apart), height: Metrics.SpaceMark.room)
            .overlay { signs }
            .animation(.spring(duration: Metrics.SpaceMark.stretch, bounce: 0.35), value: shown)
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
