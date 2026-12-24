import SwiftUI

/// The sizes a chat's composer is drawn to, its recorder and its panel, measured from WhatsApp's in
/// points on an iPhone 393 points wide.
extension Metrics {
    /// The row a message is written in: round buttons either side of the field, as tall as they are
    /// while it holds one line.
    enum Composer {
        /// How big a picture attached to the message being written shows, how round, the room
        /// between two and round them, and the × that takes one off.
        static let attached: CGFloat = 64
        static let attachedCorners: CGFloat = 12
        static let attachedGap: CGFloat = 12
        static let attachedEdge: CGFloat = 12
        static let cross: CGFloat = 20
        static let control: CGFloat = 40
        static let gap: CGFloat = 8
        /// From the screen's sides to the row, and from what's under it: the home indicator's room,
        /// or the keyboard.
        static let side: CGFloat = 16
        static let bottom: CGFloat = 6
        /// Around the text in the field, which one line fills to the buttons' height.
        static let textSide: CGFloat = 14
        static let textEdge: CGFloat = 9
        static let plus = Font.system(size: 22)
        static let glyph = Font.system(size: 18)
        static let send = Font.system(size: 18, weight: .semibold)
        static let queue = Font.system(size: 15, weight: .semibold)
    }

    /// The composer while it records.
    enum Recorder {
        /// The bar while a finger holds the mic: the mic that blinks and the time beside it.
        static let mic = Font.system(size: 22)
        static let micWidth: CGFloat = 40
        static let time = Font.system(size: 22, weight: .light)
        /// How far a finger slides to drop what it recorded, and to get to the lock.
        static let cancel: CGFloat = 110
        static let lock: CGFloat = 130
        /// The track over the mic that the finger slides up to the lock: from the lock's end down
        /// past the mic, and once the finger is there, no more than the lock and its room.
        static let track = CGSize(width: 56, height: 168)
        static let trackCaught: CGFloat = 66
        static let trackSink: CGFloat = 8
        static let trackTop: CGFloat = 18
        static let trackGap: CGFloat = 12
        /// Locked: what was heard, over the buttons.
        static let heard: CGFloat = 52
        static let heardLeading: CGFloat = 13
        static let heardTrailing: CGFloat = 17
        static let heardGap: CGFloat = 12
        /// A dot of the waveform, how far apart two stand, and the tallest a loud one gets.
        static let dot: CGFloat = 2.4
        static let dotStep: CGFloat = 4.33
        static let loudest: CGFloat = 26
    }

    /// The panel that takes the keyboard's place.
    enum Panel {
        /// How tall the keyboard is taken to stand before one has shown on this phone, held upright
        /// and sideways.
        static let keyboard: Double = 336
        static let keyboardSideways: Double = 230
        /// How far under the keyboard's top the panel's is.
        static let gap: CGFloat = 5
        static let top: CGFloat = 23
        static let tile = CGSize(width: 58, height: 38)
        static let tileGap: CGFloat = 7
        static let glyph = Font.system(size: 21)
        static let row: CGFloat = 46
    }
}
