import Observation
import SwiftUI

/// Whether a terminal's font size shows over it: from a pinch setting out until a moment after the
/// fingers lift.
@MainActor
@Observable
final class FontSizing {
    /// How long the size stays once the fingers lift.
    private static let dwell = Duration.milliseconds(700)

    private(set) var shown = false
    @ObservationIgnored private var fading: Task<Void, Never>?

    func begin() {
        fading?.cancel()
        fading = nil
        guard !shown else { return }
        withAnimation(.snappy(duration: 0.2)) { shown = true }
    }

    func end() {
        fading?.cancel()
        fading = Task {
            try? await Task.sleep(for: Self.dwell)
            guard !Task.isCancelled else { return }
            withAnimation(.easeOut(duration: 0.25)) { shown = false }
        }
    }
}
