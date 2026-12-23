import SwiftUI

/// A part of the composer that stands on glass. They all stand on one block of it
/// (`GlassEffectContainer`): a part that comes pulls out of the glass beside it, one that goes melts
/// back into it, and one that takes another's place, by the same name, takes its glass.
enum ComposerPart: Hashable {
    /// The `+`, and what drops a recording.
    case leading
    case field
    case camera
    case pause
    /// The last button, whatever it's for.
    case last
    case queue
    case track
}

extension View {
    /// Stands on the composer's `block` of glass as `part`.
    func composerGlass(
        _ part: ComposerPart,
        in block: Namespace.ID,
        shape: some Shape = .capsule,
        tint: Color? = nil
    ) -> some View {
        glassEffect(.regular.tint(tint).interactive(), in: shape)
            .glassEffectID(part, in: block)
    }

    /// Fills a round button of the composer's, all of which takes a touch.
    func composerButton() -> some View {
        frame(width: Metrics.Composer.control, height: Metrics.Composer.control)
            .contentShape(.circle)
    }
}
