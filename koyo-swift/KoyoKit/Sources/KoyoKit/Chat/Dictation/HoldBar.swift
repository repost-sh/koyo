import SwiftUI

/// What the composer's field shows while a finger holds the mic: the mic blinking red and how long
/// it has heard, on the leading side, and in the middle that sliding there drops it.
struct HoldBar: View {
    let dictation: Dictation
    @Environment(\.palette) private var palette
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ZStack {
            SlideToCancel(dictation: dictation)
            HStack(spacing: 4) {
                Image(systemName: "mic.fill")
                    .font(Metrics.Recorder.mic)
                    .foregroundStyle(palette.failed)
                    .phaseAnimator([1, 0.12]) { mic, shown in
                        mic.opacity(reduceMotion ? 1 : shown)
                    } animation: { _ in
                        .easeInOut(duration: 0.55)
                    }
                    .frame(width: Metrics.Recorder.micWidth)
                    .accessibilityHidden(true)
                RecordedTime(dictation: dictation)
                    .font(Metrics.Recorder.time)
                Spacer()
            }
        }
        .frame(height: Metrics.Composer.control)
        .allowsHitTesting(false)
    }
}

/// That sliding to the leading side drops the recording, going along with the finger as it does.
private struct SlideToCancel: View {
    let dictation: Dictation
    @Environment(\.palette) private var palette
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let slid = dictation.slid.width
        HStack(spacing: 5) {
            Text(Words.slideToCancel)
            Image(systemName: "chevron.left")
                .font(.system(size: 15, weight: .medium))
        }
        .font(.body)
        .foregroundStyle(palette.muted)
        .modifier(Shimmer(moves: !reduceMotion))
        .offset(x: slid * 0.6)
        .opacity(1 - min(1, -slid / Metrics.Recorder.cancel))
    }
}

/// A light that passes over what it's on, from the trailing side to the leading one, the way the
/// finger is asked to go.
private struct Shimmer: ViewModifier {
    let moves: Bool
    @State private var passed = false

    func body(content: Content) -> some View {
        content
            .overlay {
                if moves {
                    content
                        .foregroundStyle(.primary)
                        .mask {
                            GeometryReader { room in
                                LinearGradient(
                                    colors: [.clear, .black, .clear],
                                    startPoint: .leading,
                                    endPoint: .trailing
                                )
                                .frame(width: room.size.width * 0.5)
                                .offset(x: room.size.width * (passed ? -0.6 : 1.1))
                            }
                        }
                        .accessibilityHidden(true)
                }
            }
            .onAppear {
                withAnimation(.linear(duration: 1.6).repeatForever(autoreverses: false)) {
                    passed = true
                }
            }
    }
}
