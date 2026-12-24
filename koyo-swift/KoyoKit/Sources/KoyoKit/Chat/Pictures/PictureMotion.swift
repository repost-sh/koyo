import SwiftUI

/// How the viewer stands as a finger pulls its picture and as it opens and closes: how the picture
/// that shows is posed, how dark what's behind it is, and whether the buttons show. It changes each
/// frame of a pull, so only what draws one of these reads it, and the rest of the viewer isn't
/// drawn again.
@MainActor
@Observable
final class PictureMotion {
    var pose = PicturePose.whole
    var dark: Double = 0
    var buttons = false
    var visible = false
    /// How the picture that shows fits the screen, which it's cropped from on its way to its tile.
    @ObservationIgnored var fits: CGSize?
}

/// The black behind the pictures.
struct PictureBackdrop: View {
    let motion: PictureMotion

    var body: some View { Color.black.opacity(motion.dark) }
}

/// Shows a part of the viewer's, its buttons or its pages, while they show.
struct ShownWhile: ViewModifier {
    let motion: PictureMotion
    let part: KeyPath<PictureMotion, Bool>

    func body(content: Content) -> some View {
        let shows = motion[keyPath: part]
        content
            .opacity(shows ? 1 : 0)
            .allowsHitTesting(shows)
    }
}

/// Stands the viewer's pages, of which one shows, as its picture is posed.
struct Posed: ViewModifier {
    let motion: PictureMotion

    func body(content: Content) -> some View {
        let pose = motion.pose
        content
            .clipShape(PictureCrop(crop: pose.crop, scale: pose.scale, fits: motion.fits))
            .scaleEffect(pose.scale)
            .offset(pose.offset)
    }
}

/// What shows of a page: all of it, or the picture's middle as far as it's cropped to a square, its
/// corners round as its tile's.
private struct PictureCrop: Shape {
    var crop: CGFloat
    var scale: CGFloat
    let fits: CGSize?

    nonisolated var animatableData: AnimatablePair<CGFloat, CGFloat> {
        get { AnimatablePair(crop, scale) }
        set { (crop, scale) = (newValue.first, newValue.second) }
    }

    nonisolated func path(in page: CGRect) -> Path {
        guard crop > 0, let fits else { return Path(page) }
        let square = min(fits.width, fits.height)
        let cropped = { (side: CGFloat) in side + (square - side) * crop }
        let size = CGSize(width: cropped(fits.width), height: cropped(fits.height))
        let origin = CGPoint(x: page.midX - size.width / 2, y: page.midY - size.height / 2)
        return Path(
            roundedRect: CGRect(origin: origin, size: size),
            cornerRadius: crop * Metrics.Chat.pictureCorners / max(0.01, scale),
            style: .continuous
        )
    }
}
