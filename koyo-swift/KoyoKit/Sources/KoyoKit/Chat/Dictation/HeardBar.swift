import SwiftUI

/// What the composer's field shows while a dictation records with no finger on it: how long it has
/// heard, and how loud.
struct HeardBar: View {
    let dictation: Dictation
    @Environment(\.palette) private var palette

    var body: some View {
        HStack(spacing: Metrics.Recorder.heardGap) {
            RecordedTime(dictation: dictation)
                .font(.body.weight(.semibold))
                .accessibilityIdentifier("dictation-time")
            Waveform(dictation: dictation)
                .foregroundStyle(palette.muted)
        }
        .padding(.leading, Metrics.Recorder.heardLeading)
        .padding(.trailing, Metrics.Recorder.heardTrailing)
        .frame(height: Metrics.Recorder.heard)
    }
}

/// How long a dictation has heard, in a view of its own, which alone is drawn again as that grows.
struct RecordedTime: View {
    let dictation: Dictation

    var body: some View {
        Text(Words.recorded(dictation.seconds))
            .monospacedDigit()
    }
}
