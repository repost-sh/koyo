import SwiftUI

/// The track over the mic a finger holds, which it slides up as one unlocks a phone: its foot goes
/// with the finger and the lock at its head rises and closes as far as the finger has come, until
/// the finger is at the lock. It turns red then, caught, and the track goes on its own, the
/// recording staying on with no finger on it.
struct LockTrack: View {
    let dictation: Dictation
    let block: Namespace.ID
    @Environment(\.palette) private var palette
    /// Whether it has come out of the mic to its whole length.
    @State private var out = false

    var body: some View {
        let slid = (-dictation.slid.height / Metrics.Recorder.lock).clamped(to: 0...1)
        let caught = slid == 1
        VStack(spacing: Metrics.Recorder.trackGap) {
            LockGlyph(closed: slid)
                .foregroundStyle(caught ? palette.failed : palette.muted)
                .scaleEffect(caught ? 1.2 : 1)
            Image(systemName: "chevron.up")
                .font(.system(size: 15, weight: .medium))
                .foregroundStyle(palette.muted)
                .opacity(1 - min(1, slid * 1.4))
            Spacer(minLength: 0)
        }
        .padding(.top, Metrics.Recorder.trackTop)
        .frame(width: Metrics.Recorder.track.width, height: length(slid), alignment: .top)
        .clipShape(.capsule)
        .composerGlass(.track, in: block)
        .offset(y: Metrics.Recorder.trackSink - slid * Metrics.Recorder.lock)
        .animation(.spring(duration: 0.25, bounce: 0.5), value: caught)
        .onAppear {
            withAnimation(.spring(duration: 0.4, bounce: 0.15)) { out = true }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    /// How long it is with the finger `slid` of the way up it.
    private func length(_ slid: CGFloat) -> CGFloat {
        let whole = Metrics.Recorder.track.height
        guard out else { return Metrics.Recorder.track.width }
        return whole - (whole - Metrics.Recorder.trackCaught) * slid
    }
}

/// A padlock `closed` that much, from 0, its shackle up and free of the body, to 1, when it's
/// filled.
private struct LockGlyph: View {
    private static let body = CGSize(width: 16, height: 12.5)
    private static let shackle = CGSize(width: 9.5, height: 9)
    /// How far up the shackle stands when it's open.
    nonisolated private static let lift: CGFloat = 5
    private static let line: CGFloat = 1.8

    let closed: CGFloat

    var body: some View {
        VStack(spacing: 0) {
            Shackle(closed: closed)
                .stroke(style: StrokeStyle(lineWidth: Self.line, lineCap: .round))
                .frame(width: Self.shackle.width, height: Self.shackle.height)
                .offset(y: -Self.lift * (1 - closed))
            RoundedRectangle(cornerRadius: 3, style: .continuous)
                .strokeBorder(lineWidth: closed == 1 ? Self.body.height / 2 : Self.line)
                .frame(width: Self.body.width, height: Self.body.height)
        }
        .padding(.top, Self.lift)
    }

    /// The shackle: a leg in the body, and over to the other, which stands free of it until it's
    /// closed.
    private struct Shackle: Shape {
        var closed: CGFloat

        var animatableData: CGFloat {
            get { closed }
            set { closed = newValue }
        }

        func path(in rect: CGRect) -> Path {
            let radius = rect.width / 2
            let free = (rect.height - radius) * 0.55 * (1 - closed)
            var path = Path()
            path.move(to: CGPoint(x: rect.maxX, y: rect.maxY + LockGlyph.lift * (1 - closed)))
            path.addLine(to: CGPoint(x: rect.maxX, y: rect.minY + radius))
            path.addArc(
                center: CGPoint(x: rect.midX, y: rect.minY + radius),
                radius: radius,
                startAngle: .zero,
                endAngle: .degrees(180),
                clockwise: true
            )
            path.addLine(to: CGPoint(x: rect.minX, y: rect.maxY - free))
            return path
        }
    }
}
