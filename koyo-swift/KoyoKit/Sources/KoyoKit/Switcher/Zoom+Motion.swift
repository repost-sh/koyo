import SwiftUI

/// How the space moves between its zooms.
extension Zoom {
    /// How the zoom settles once let go, at `velocity`, its share of the way to go a second:
    /// critically damped, in about 0.4 s.
    static func settling(velocity: CGFloat = 0) -> Animation {
        .interpolatingSpring(duration: 0.4, bounce: 0, initialVelocity: velocity)
    }

    /// How the overview's bottom and canvas come, and go, as `heading` changes: only they, so
    /// nothing else, the header least, animates with them.
    static let coming = Animation.easeOut(duration: 0.05)
    static let going = Animation.easeOut(duration: 0.18)
}
