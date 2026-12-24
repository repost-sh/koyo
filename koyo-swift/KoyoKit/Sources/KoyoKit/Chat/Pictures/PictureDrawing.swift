import ImageIO
import KoyoPhone
import KoyoWire
import UIKit

/// A chat's pictures decoded to be drawn, off the main thread, and kept while there's memory for
/// them, so one drawn before, or got ready before it's reached, is drawn at once.
@MainActor
enum PictureDrawing {
    /// How large a picture is drawn: as small tiles are, a chat's work's and the strip's; as a
    /// message's and the library's are; as the one picture of an answer is; or whole.
    enum Size: CaseIterable {
        case small, tile, large, whole

        var copy: PictureCopy { self == .whole ? .screen : .thumbnail }

        /// What its shorter side is drawn at, in pixels, where that's less than its copy has.
        fileprivate var shorter: Int? {
            switch self {
            case .small: 168
            case .tile: 336
            case .large: 480
            case .whole: nil
            }
        }

        /// How much is kept: a screen of tiles or two; whole, the one the viewer shows and the one
        /// at each side of it.
        fileprivate var megabytes: Int {
            switch self {
            case .small, .large: 8
            case .tile: 24
            case .whole: 40
            }
        }
    }

    private struct Drawing: Hashable {
        let picture: String
        let size: Size
    }

    private static let drawn = Dictionary(
        uniqueKeysWithValues: Size.allCases.map { size in
            let cache = NSCache<NSString, UIImage>()
            cache.totalCostLimit = size.megabytes << 20
            return (size, cache)
        }
    )
    private static var drawing: [Drawing: Task<UIImage?, Never>] = [:]
    /// The longest side of a picture drawn, in pixels: a larger copy is no longer.
    nonisolated private static let longest = 2048

    /// `picture` at `size`, if it's been drawn and is still kept.
    static func kept(_ picture: String, _ size: Size) -> UIImage? {
        drawn[size]?.object(forKey: picture as NSString)
    }

    /// The best of `picture` that's kept, to stand in for it whole until that's drawn.
    static func best(_ picture: String) -> UIImage? {
        Size.allCases.reversed().lazy.compactMap { kept(picture, $0) }.first
    }

    /// Lets go of the pictures drawn whole, as the viewer closes.
    static func forgetWhole() { drawn[.whole]?.removeAllObjects() }

    /// `picture` of `album` at `size`, read from its host if it wasn't, once for all that ask for
    /// it at the same time; nil while it can't be.
    static func draw(
        _ picture: Attachment,
        _ size: Size,
        of album: any PictureAlbum
    ) async -> UIImage? {
        if let kept = kept(picture.id, size) { return kept }
        let asked = Drawing(picture: picture.id, size: size)
        if let running = drawing[asked] { return await running.value }
        let task = Task { () -> UIImage? in
            guard let url = await album.read(picture, as: size.copy),
                let image = await decode(url, shorter: size.shorter),
                let bitmap = image.cgImage
            else { return nil }
            let cost = bitmap.bytesPerRow * bitmap.height
            drawn[size]?.setObject(image, forKey: picture.id as NSString, cost: cost)
            return image
        }
        drawing[asked] = task
        defer { drawing[asked] = nil }
        return await task.value
    }

    /// The picture at `url` decoded, ready to draw: with its shorter side `shorter` pixels at most
    /// when that's said, and its longer one `longest` whatever it is.
    @concurrent
    private static func decode(_ url: URL, shorter: Int?) async -> UIImage? {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
            let known = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
            let width = known[kCGImagePropertyPixelWidth] as? Int,
            let height = known[kCGImagePropertyPixelHeight] as? Int,
            width > 0, height > 0
        else { return nil }
        let (long, short) = (max(width, height), min(width, height))
        let asked = shorter.map { ($0 * long + short - 1) / short } ?? long
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: min(asked, long, longest),
        ]
        guard let drawn = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
        else { return nil }
        return await UIImage(cgImage: drawn).byPreparingForDisplay()
    }
}
