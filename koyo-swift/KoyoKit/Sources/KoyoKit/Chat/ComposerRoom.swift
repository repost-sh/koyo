import CoreGraphics

/// The room a chat's composer takes over its page's bottom, which the pane strip floats over.
enum ComposerRoom {
    /// The room reserved for the composer, falling back to the default height before measurement.
    static func height(for measured: CGFloat) -> CGFloat {
        measured > 0 ? measured : Metrics.Chat.composerFallback
    }
}
