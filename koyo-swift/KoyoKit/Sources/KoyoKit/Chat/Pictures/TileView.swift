import KoyoPhone
import KoyoWire
import SwiftUI
import UIKit

/// A picture of an album small, filling a square: at once when it was drawn before, else as it's
/// read, and again once its host is back when it couldn't be, a photo's symbol in its place until
/// then. It holds the picture only while it's near, in sight or about to be, so a long chat's tiles
/// hold no more than a screen's or two. A chat may have hundreds, so it's one view and a layer.
final class TileView: UIView {
    /// What it's drawn on and round it.
    struct Look: Equatable {
        let ground: UIColor
        let symbol: UIColor
        let line: UIColor
        let corners: CGFloat
    }

    /// What a touch does; without it, touches are what's round it's.
    var touched: (() -> Void)? {
        didSet { isUserInteractionEnabled = touched != nil }
    }
    /// What including it in the message does, from the menu holding it down opens; without it, there's
    /// none.
    var includes: (() -> Void)?
    /// Whether its picture is near being seen.
    var isNear = false {
        didSet { if isNear != oldValue { refresh() } }
    }
    /// Whether its picture is out of it, in the viewer.
    var isOut = false {
        didSet { alpha = isOut ? 0 : 1 }
    }
    /// What says whether it's near, for one in a page that keeps all of its tiles.
    weak var sight: TileSight?
    private(set) var picture: Attachment?

    private let image = UIImageView()
    private let symbol = UIImageView()
    private var album: (any PictureAlbum)?
    private var size = PictureDrawing.Size.tile
    private var host: DeviceState?
    private var look: Look?
    private var loading: Task<Void, Never>?

    override init(frame: CGRect) {
        super.init(frame: frame)
        clipsToBounds = true
        layer.cornerCurve = .continuous
        image.contentMode = .scaleAspectFill
        symbol.contentMode = .center
        for view in [symbol, image] { addSubview(view) }
        addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(touch)))
        addInteraction(UIContextMenuInteraction(delegate: self))
        isAccessibilityElement = true
        accessibilityTraits = .button
        accessibilityIdentifier = "chat-picture"
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (tile: Self, _) in
            tile.drawLine()
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    @objc private func touch() { touched?() }

    override func accessibilityActivate() -> Bool {
        touched?()
        return touched != nil
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        image.frame = bounds
        symbol.frame = bounds
        sight?.look(at: self)
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        sight?.look(at: self)
    }

    /// Shows `picture` of `album`, whose host is in the state `host`, drawn at `size`.
    func show(
        _ picture: Attachment,
        of album: any PictureAlbum,
        at size: PictureDrawing.Size,
        host: DeviceState?
    ) {
        let same = self.picture == picture && self.size == size
        guard !same || self.host != host else { return }
        self.picture = picture
        self.album = album
        self.size = size
        self.host = host
        accessibilityLabel = picture.called
        if !same {
            image.image = nil
            symbol.image = UIImage(systemName: picture.symbol)
        }
        refresh()
    }

    func stand(in look: Look) {
        guard self.look != look else { return }
        self.look = look
        backgroundColor = look.ground
        symbol.tintColor = look.symbol
        layer.cornerRadius = look.corners
        layer.borderWidth = look.corners > 0 ? 1 / max(1, traitCollection.displayScale) : 0
        drawLine()
    }

    private func drawLine() {
        layer.borderColor = look?.line.resolvedColor(with: traitCollection).cgColor
    }

    /// Takes its picture up as it's near, and lets go of it as it's not.
    private func refresh() {
        guard isNear, let picture, let album else {
            loading?.cancel()
            loading = nil
            image.image = nil
            return
        }
        guard image.image == nil else { return }
        loading?.cancel()
        image.image = PictureDrawing.kept(picture.id, size)
        guard image.image == nil else { return }
        loading = Task { [weak self, size] in
            let drawn = await PictureDrawing.draw(picture, size, of: album)
            if !Task.isCancelled { self?.image.image = drawn }
        }
    }
}

extension TileView: UIContextMenuInteractionDelegate {
    func contextMenuInteraction(
        _ interaction: UIContextMenuInteraction,
        configurationForMenuAtLocation place: CGPoint
    ) -> UIContextMenuConfiguration? {
        guard let picture, let album, let includes else { return nil }
        let menu = PictureMenu(picture: picture, album: album, include: includes)
        return UIContextMenuConfiguration(actionProvider: { [weak self] _ in
            self.map(menu.made(over:))
        })
    }

    func contextMenuInteraction(
        _ interaction: UIContextMenuInteraction,
        configuration: UIContextMenuConfiguration,
        highlightPreviewForItemWithIdentifier identifier: any NSCopying
    ) -> UITargetedPreview? {
        let shape = UIPreviewParameters()
        shape.visiblePath = UIBezierPath(
            roundedRect: bounds,
            cornerRadius: layer.cornerRadius
        )
        return UITargetedPreview(view: self, parameters: shape)
    }
}

extension TileView.Look {
    init(_ palette: Palette, corners: CGFloat = 0) {
        self.init(
            ground: UIColor(palette.text.opacity(0.08)),
            symbol: UIColor(palette.muted),
            line: UIColor(palette.hairline),
            corners: corners
        )
    }
}

/// Which tiles of a page that keeps all of its tiles are near what's in sight: told each as it's laid
/// out, and all of them again as the page is scrolled some way. One look at them all costs less than
/// each following the scroll.
@MainActor
final class TileSight {
    /// How far out of sight a tile is still near, and how far a scroll goes before they're looked at
    /// again.
    private static let near: CGFloat = 500
    private static let step: CGFloat = 120

    private let tiles = NSHashTable<TileView>.weakObjects()
    private weak var scroll: UIScrollView?
    private var following: NSKeyValueObservation?
    private var looked = CGPoint.zero

    func look(at tile: TileView) {
        guard tile.window != nil else {
            tile.isNear = false
            return
        }
        tiles.add(tile)
        guard
            let around = sequence(first: tile as UIView, next: \.superview)
                .lazy.compactMap({ $0 as? UIScrollView }).first
        else {
            tile.isNear = true
            return
        }
        if around !== scroll { follow(around) }
        place(tile, in: around)
    }

    private func follow(_ scroll: UIScrollView) {
        self.scroll = scroll
        looked = scroll.contentOffset
        following = scroll.observe(\.contentOffset) { [weak self] _, _ in
            MainActor.assumeIsolated { self?.scrolled() }
        }
    }

    private func scrolled() {
        guard let scroll else { return }
        let now = scroll.contentOffset
        guard abs(now.y - looked.y) > Self.step || abs(now.x - looked.x) > Self.step else {
            return
        }
        looked = now
        for tile in tiles.allObjects where tile.window != nil { place(tile, in: scroll) }
    }

    private func place(_ tile: TileView, in scroll: UIScrollView) {
        let sight = scroll.bounds.insetBy(dx: -Self.near, dy: -Self.near)
        tile.isNear = sight.intersects(tile.convert(tile.bounds, to: scroll))
    }
}

/// A `TileView` among SwiftUI's views, in the page of the gallery it's in. A picture included is in
/// two of a chat's tiles: it's the one touched that the viewer takes it out of.
struct TileFace: UIViewRepresentable {
    let picture: Attachment
    let album: any PictureAlbum
    let size: PictureDrawing.Size
    let host: DeviceState?
    let look: TileView.Look
    let gallery: PictureGallery?
    var touched: (() -> Void)?
    var includes: (() -> Void)?

    func makeUIView(context: Context) -> TileView {
        let tile = TileView()
        tile.sight = gallery?.sight
        tile.isNear = gallery == nil
        return tile
    }

    func updateUIView(_ tile: TileView, context: Context) {
        tile.touched = touched.map { touched in
            { [weak tile, weak gallery] in
                if let tile { gallery?.add(tile) }
                touched()
            }
        }
        tile.includes = includes
        tile.stand(in: look)
        tile.show(picture, of: album, at: size, host: host)
        gallery?.add(tile)
    }
}
