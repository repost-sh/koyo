import UIKit
import XCTest

/// The screen as it shows now, read a point at a time: what is drawn where, which the app's
/// elements don't say, as how far a page is drawn and whether a card's ring is drawn around it.
struct ScreenPicture {
    private let pixels: [UInt8]
    private let width: Int
    private let height: Int
    private let scale: CGFloat

    /// The screen as it shows now.
    @MainActor
    init() throws {
        let shot = XCUIScreen.main.screenshot().image
        let image = try XCTUnwrap(shot.cgImage, "the screen's picture has no pixels")
        width = image.width
        height = image.height
        scale = shot.scale
        var pixels = [UInt8](repeating: 0, count: width * height * 4)
        let drawn = pixels.withUnsafeMutableBytes { buffer in
            guard
                let context = CGContext(
                    data: buffer.baseAddress,
                    width: image.width,
                    height: image.height,
                    bitsPerComponent: 8,
                    bytesPerRow: image.width * 4,
                    space: CGColorSpaceCreateDeviceRGB(),
                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
                )
            else { return false }
            context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
            return true
        }
        XCTAssertTrue(drawn, "the screen's picture can't be read")
        self.pixels = pixels
    }

    /// The colour at `point`, in the screen's points, as its red, green and blue.
    func color(at point: CGPoint) -> [Int] {
        let x = min(max(0, Int(point.x * scale)), width - 1)
        let y = min(max(0, Int(point.y * scale)), height - 1)
        let at = (y * width + x) * 4
        return (0..<3).map { Int(pixels[at + $0]) }
    }

    /// How far it differs from `other` over `rect`, in the screen's points: the mean of the
    /// differences of their colours a point apart, 0 where they show the same.
    func difference(from other: ScreenPicture, in rect: CGRect) -> Double {
        let points = stride(from: rect.minY, to: rect.maxY, by: 1).flatMap { y in
            stride(from: rect.minX, to: rect.maxX, by: 1).map { CGPoint(x: $0, y: y) }
        }
        let total = points.reduce(0) { sum, point in
            sum + zip(color(at: point), other.color(at: point)).reduce(0) { $0 + abs($1.0 - $1.1) }
        }
        return Double(total) / Double(max(1, points.count * 3))
    }

    /// Where the colour down the line `x` points from the screen's leading edge, from `top` to
    /// `bottom`, first stops being the line's at `top`: how far down, and the colour there and
    /// at `top`; nil when the one colour runs the whole way, as a page's ground does down a page
    /// that fills the screen.
    func firstBreak(down x: CGFloat, from top: CGFloat, to bottom: CGFloat) -> Break? {
        let ground = color(at: CGPoint(x: x, y: top))
        let at = stride(from: top, through: bottom, by: 1).first { y in
            zip(color(at: CGPoint(x: x, y: y)), ground).contains { abs($0 - $1) > 24 }
        }
        return at.map { Break(at: $0, seen: color(at: CGPoint(x: x, y: $0)), ground: ground) }
    }

    /// Where a colour down the screen stops: how far down, the colour seen there, and the one it
    /// stopped being.
    struct Break {
        let at: CGFloat
        let seen: [Int]
        let ground: [Int]
    }
}
