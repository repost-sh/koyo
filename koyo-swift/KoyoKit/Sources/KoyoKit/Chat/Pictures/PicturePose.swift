import SwiftUI

/// How the picture that shows stands: whole in the middle of the screen, following a finger, or in
/// its tile, cropped to the tile's square.
struct PicturePose: Equatable {
    var offset = CGSize.zero
    var scale: CGFloat = 1
    /// How far it's cropped to a square: not at all at 0, wholly at 1.
    var crop: CGFloat = 0

    static let whole = PicturePose()

    /// Pulled down `by` a finger on a screen `height` tall: with the finger, smaller as it goes.
    init(pulled by: CGSize, height: CGFloat) {
        offset = by
        scale = 1 - 0.4 * Self.share(of: by, height: height)
    }

    /// In the tile at `place`, for a picture that fits a screen of `size` as `fits`.
    init(in place: CGRect, size: CGSize, fits: CGSize) {
        offset = CGSize(width: place.midX - size.width / 2, height: place.midY - size.height / 2)
        scale = place.width / max(1, min(fits.width, fits.height))
        crop = 1
    }

    private init() {}

    /// How far of the way to gone a pull `by` a finger is, from 0 to 1.
    static func share(of by: CGSize, height: CGFloat) -> CGFloat {
        (by.height / max(1, height * 0.5)).clamped(to: 0...1)
    }
}

extension CGSize {
    /// This size as it fits `room`, its shape kept.
    func fitting(_ room: CGSize) -> CGSize {
        guard width > 0, height > 0 else { return room }
        let scale = min(room.width / width, room.height / height)
        return CGSize(width: width * scale, height: height * scale)
    }
}
