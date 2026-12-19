import KoyoWire
import SwiftUI

/// What goes on in a session or a worktree, in the Mac's signs (`chat/sign.rs`): a dot while
/// something in it has something for the person, and after it a spinner while something works,
/// with how many subagents work up and right of it once there's more than one. Each shows whatever
/// the other does, nothing when there's nothing to say, and it says aloud what it shows.
struct ActivitySign: View {
    @Environment(\.palette) private var palette
    let activity: Activity

    var body: some View {
        if let said = Words.activity(activity) {
            HStack(spacing: Metrics.Sign.gap) {
                if activity.attention != nil {
                    Circle()
                        .fill(palette.waiting)
                        .frame(width: Metrics.Sign.dot, height: Metrics.Sign.dot)
                }
                if let pace = activity.work.pace {
                    HStack(alignment: .top, spacing: 0) {
                        Spinner(pace: pace)
                        if activity.work.beside.subagents > 1 {
                            Text("x\(activity.work.beside.subagents)")
                                .font(Metrics.Sign.count)
                                .foregroundStyle(palette.muted)
                                .offset(y: -Metrics.Sign.raised)
                        }
                    }
                    .frame(height: Metrics.Sign.spinner, alignment: .top)
                }
            }
            .fixedSize()
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(said)
        }
    }
}

/// The Mac's spinner (`chat/spinner.rs`): a small ring with a gap in it, `size` across, its line
/// bold for its size, in amber while an agent's at it and a faded amber while all there is is what
/// one left running in the background. Each is as far round as every other, and stands still
/// while what's drawn here doesn't move (`liveAnimations`).
struct Spinner: View {
    @Environment(\.palette) private var palette
    let pace: Work.Pace
    var size = Metrics.Sign.spinner
    @Environment(\.liveAnimations) private var live

    /// How long a turn takes.
    private static let turn: TimeInterval = 0.85
    /// How much of the ring is drawn, the rest being its gap.
    private static let drawn: CGFloat = 0.75

    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 60, paused: !live)) { context in
            Circle()
                .inset(by: line / 2)
                .trim(from: 0, to: Self.drawn)
                .stroke(
                    pace == .agent ? palette.working : palette.workingFaded,
                    style: StrokeStyle(lineWidth: line, lineCap: .round)
                )
                .rotationEffect(.degrees(live ? Self.angle(at: context.date) : 0))
        }
        .frame(width: size, height: size)
    }

    /// Its line, as bold for its size as the sign's spinner's.
    private var line: CGFloat {
        Metrics.Sign.line * size / Metrics.Sign.spinner
    }

    private static func angle(at date: Date) -> Double {
        date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: turn) / turn * 360
    }
}
