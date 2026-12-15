import SwiftUI

/// What a live run is working on, as the Mac's live row says it (`chat/rows.rs`): its line,
/// quiet and small, under a glow that goes over it while it works, and how long what it works
/// on has taken, once it's taken a second, counting on each second while what's drawn here moves
/// (`liveAnimations`), and as it was when drawn while it doesn't.
struct LiveLine: View {
    let line: String
    /// What it works on, by its item's id: the time is told from when that came.
    let working: String?
    @State private var since = Date.now
    @Environment(\.liveAnimations) private var live

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Glowing(text: line)
            if live {
                TimelineView(.periodic(from: since, by: 1)) { context in
                    taken(at: context.date)
                }
            } else {
                taken(at: .now)
            }
        }
        .font(Metrics.Chat.work)
        .foregroundStyle(Palette.muted)
        .onChange(of: working) { since = .now }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("chat-live")
    }

    /// How long what it works on has taken at `date`, once it's taken a second.
    @ViewBuilder
    private func taken(at date: Date) -> some View {
        let seconds = Int(date.timeIntervalSince(since))
        if seconds > 0 {
            Text(Words.taken(seconds: seconds))
                .monospacedDigit()
                .fixedSize()
        }
    }
}

/// Text with a glow going over it, as what's at work shows on the Mac (`ShimmerText`): a band
/// of light, as strong at its middle as the Mac's, a little over half as wide as the words,
/// going across them every two seconds, drawn twenty times a second while what's drawn here moves
/// (`liveAnimations`), and still while it doesn't.
struct Glowing: View {
    let text: String
    @Environment(\.colorScheme) private var scheme
    @Environment(\.liveAnimations) private var live

    /// How long the glow takes to go across.
    private static let sweep: TimeInterval = 2
    /// How far the glow reaches each side of its middle, as a share of the text's width.
    private static let reach: CGFloat = 0.3

    var body: some View {
        FittedTitle(title: text, titleStyle: AnyShapeStyle(Palette.muted))
            .overlay {
                TimelineView(.animation(minimumInterval: 1 / 20, paused: !live)) { context in
                    FittedTitle(title: text, titleStyle: AnyShapeStyle(Color.white))
                        .mask { band(at: phase(of: context.date)) }
                }
                .accessibilityHidden(true)
            }
    }

    /// How far through its sweep the glow is at `date`, from 0 to 1.
    private func phase(of date: Date) -> CGFloat {
        CGFloat(date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: Self.sweep))
            / Self.sweep
    }

    /// The band at `phase` of its way across: its middle goes from just before the text's start
    /// to just past its end, brightest there and gone at its reach.
    private func band(at phase: CGFloat) -> some View {
        let margin = Self.reach + 0.05
        let middle = phase * (1 + margin * 2) - margin
        let peak = scheme == .dark ? 0.6 : 0.75
        return LinearGradient(
            stops: [
                .init(color: .clear, location: 0),
                .init(color: .black.opacity(peak), location: 0.5),
                .init(color: .clear, location: 1),
            ],
            startPoint: UnitPoint(x: middle - Self.reach, y: 0.5),
            endPoint: UnitPoint(x: middle + Self.reach, y: 0.5)
        )
    }
}
