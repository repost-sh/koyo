import CoreGraphics
import Metal

/// One texture of a glyph atlas, its glyphs packed in shelves: it starts small, and grows to
/// twice its side each time it fills, its glyphs copied where they were so every place it gave
/// stays good, up to the largest; full at the largest, its atlas starts over. Its smaller levels
/// are made only for a frame drawn smaller than its own size, once glyphs were added since they
/// were last made.
@MainActor
final class AtlasSheet {
    /// What its texels hold: a mask's coverage, or a colour glyph's colours.
    enum Kind {
        case mask, colors

        var format: MTLPixelFormat {
            switch self {
            case .mask: .r8Unorm
            case .colors: .bgra8Unorm
            }
        }

        var texelBytes: Int {
            switch self {
            case .mask: 1
            case .colors: 4
            }
        }
    }

    private(set) var texture: any MTLTexture
    private let kind: Kind
    private var shelves = Shelves()
    private var side: Int
    /// Whether glyphs were added since the smaller levels were last made.
    private var stale = false
    private let device: any MTLDevice

    private static let first = 512
    private static let largest = 2048
    private static let levels = 4
    private static let gutter = 4

    init?(_ kind: Kind, device: any MTLDevice) {
        guard let texture = Self.texture(kind, side: Self.first, device) else { return nil }
        self.texture = texture
        self.kind = kind
        self.device = device
        side = Self.first
    }

    /// Writes `bitmap` into the sheet, grown to fit it if need be: where it went, in texels; nil
    /// when it's full at its largest.
    func place(_ bitmap: Bitmap) -> CGRect? {
        while true {
            if let origin = shelves.reserve(
                bitmap.width,
                bitmap.height,
                side: side,
                gutter: Self.gutter
            ) {
                let region = MTLRegionMake2D(origin.x, origin.y, bitmap.width, bitmap.height)
                bitmap.bytes.withUnsafeBytes { raw in
                    if let base = raw.baseAddress {
                        texture.replace(
                            region: region,
                            mipmapLevel: 0,
                            withBytes: base,
                            bytesPerRow: bitmap.bytesPerRow
                        )
                    }
                }
                stale = true
                return CGRect(x: origin.x, y: origin.y, width: bitmap.width, height: bitmap.height)
            }
            guard grow() else { return nil }
        }
    }

    /// Whether a frame drawn at `scale` of the grid's pixels reads smaller levels glyphs were
    /// added since: only one drawn smaller reads them.
    func needsLevels(at scale: CGFloat) -> Bool { stale && scale < 1 }

    /// Makes the smaller levels of what was added since.
    func makeLevels(_ blit: any MTLBlitCommandEncoder) {
        blit.generateMipmaps(for: texture)
        stale = false
    }

    /// Twice the side, the glyphs so far copied where they were; false at the largest.
    private func grow() -> Bool {
        let wider = side * 2
        guard wider <= Self.largest, let grown = Self.texture(kind, side: wider, device) else {
            return false
        }
        let bytesPerRow = side * kind.texelBytes
        var texels = [UInt8](repeating: 0, count: bytesPerRow * side)
        let region = MTLRegionMake2D(0, 0, side, side)
        texels.withUnsafeMutableBytes { raw in
            guard let base = raw.baseAddress else { return }
            texture.getBytes(base, bytesPerRow: bytesPerRow, from: region, mipmapLevel: 0)
            grown.replace(region: region, mipmapLevel: 0, withBytes: base, bytesPerRow: bytesPerRow)
        }
        texture = grown
        side = wider
        stale = true
        return true
    }

    private static func texture(
        _ kind: Kind,
        side: Int,
        _ device: any MTLDevice
    ) -> (any MTLTexture)? {
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: kind.format,
            width: side,
            height: side,
            mipmapped: true
        )
        descriptor.mipmapLevelCount = levels
        descriptor.usage = [.shaderRead]
        descriptor.storageMode = .shared
        return device.makeTexture(descriptor: descriptor)
    }
}

/// Rows of glyphs packed left to right, a new row under the last when one is full.
private struct Shelves {
    private var x = 0
    private var y = 0
    private var height = 0

    mutating func reserve(_ width: Int, _ height: Int, side: Int, gutter: Int) -> (x: Int, y: Int)?
    {
        let round = { (value: Int) in (value + gutter - 1) / gutter * gutter }
        let (w, h) = (round(width + gutter), round(height + gutter))
        if x + w > side {
            x = 0
            y += self.height
            self.height = 0
        }
        guard y + h <= side, w <= side else { return nil }
        defer {
            x += w
            self.height = max(self.height, h)
        }
        return (x, y)
    }
}
