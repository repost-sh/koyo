import SwiftUI

/// The room a chat's composer takes over its page's bottom, as its page lays it out, the most any
/// page says: what a chat's card leaves under its newest rows, so they stand at the card's bottom.
struct ComposerRoom: PreferenceKey {
    static let defaultValue: CGFloat = 0

    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) {
        value = max(value, nextValue())
    }

    /// The room reserved for the composer, falling back to the default height before measurement.
    static func height(for measured: CGFloat) -> CGFloat {
        measured > 0 ? measured : Metrics.Chat.composerFallback
    }
}
