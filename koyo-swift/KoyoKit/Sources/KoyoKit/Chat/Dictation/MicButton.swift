import SwiftUI
import UIKit

/// The composer's mic. A finger on it says a message, held or tapped (`Dictation`), which `write`
/// has written down as the finger lifts; while that's done it says so by a spinner in its place.
struct MicButton: View {
    let dictation: Dictation
    let write: () -> Void
    @Environment(\.palette) private var palette
    /// Where the finger on it came down.
    @State private var start = CGPoint.zero

    var body: some View {
        let writing = dictation.stage == .writing
        Group {
            if writing {
                ProgressView()
                    .tint(palette.onAccent)
            } else {
                Image(systemName: "mic.fill")
                    .font(Metrics.Composer.glyph)
                    .foregroundStyle(palette.onAccent)
            }
        }
        .composerButton()
        .gesture(FingerGesture { state, at in touched(state, at) })
        .accessibilityElement()
        .accessibilityLabel(writing ? Words.transcribing : Words.dictate)
        .accessibilityHint(Words.dictateHint)
        .accessibilityAddTraits(.isButton)
        .accessibilityIdentifier("composer-mic")
        .accessibilityAction {
            dictation.press()
            dictation.lock()
        }
    }

    private func touched(_ state: UIGestureRecognizer.State, _ at: CGPoint) {
        switch state {
        case .began:
            start = at
            dictation.press()
        case .changed:
            dictation.slide(by: CGSize(width: at.x - start.x, height: at.y - start.y))
        case .ended:
            if dictation.stage == .held { write() } else { dictation.lock() }
        default:
            dictation.lock()
        }
    }
}

extension View {
    /// Has a dictation felt as it moves to `stage`: as it hears, as it stays on without a finger,
    /// and as it's over.
    func dictationFelt(_ stage: Dictation.Stage) -> some View {
        sensoryFeedback(trigger: stage) { before, now in
            switch (before, now) {
            case (.idle, .pressed): .impact(weight: .medium)
            case (.held, .locking): .impact(flexibility: .rigid)
            case (.held, .idle), (.locked, .idle), (.paused, .idle): .impact(weight: .light)
            default: nil
            }
        }
    }

    /// Says why nothing was written down of what was said, while `failure` holds why.
    func dictationFailed(_ failure: Binding<DictationFailure?>) -> some View {
        trouble(
            failure.wrappedValue.map(Words.failed),
            inSettings: failure.wrappedValue == .microphoneOff,
            isPresented: Binding(isPresent: failure)
        )
    }
}
