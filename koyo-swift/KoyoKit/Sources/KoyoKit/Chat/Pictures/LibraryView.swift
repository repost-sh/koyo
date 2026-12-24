import KoyoPhone
import KoyoWire
import SwiftUI
import UIKit

/// An album's pictures in a grid as Photos lays one out: three to a row, the newest last and in sight
/// until it's scrolled. It makes the tiles in sight and uses them again, and draws those about to be
/// before they are.
struct LibraryGrid: UIViewRepresentable {
    @Environment(PictureGallery.self) private var gallery
    let pictures: [Attachment]
    let album: any PictureAlbum
    let host: DeviceState?
    let look: TileView.Look
    /// Hears that one is included in the message being written under the library.
    let included: () -> Void

    func makeUIView(context: Context) -> LibraryView {
        LibraryView(album: album, gallery: gallery)
    }

    func updateUIView(_ library: LibraryView, context: Context) {
        library.included = included
        library.show(pictures, host: host, look: look)
    }
}

final class LibraryView: UICollectionView {
    private static let columns: CGFloat = 3
    private static let gap: CGFloat = 2

    var included: () -> Void = {}
    private let album: any PictureAlbum
    private weak var gallery: PictureGallery?
    private let grid = UICollectionViewFlowLayout()
    private var pictures: [Attachment] = []
    private var host: DeviceState?
    private var look: TileView.Look?
    /// Whether it stays at its end, as it does until it's scrolled away from there.
    private var atEnd = true

    init(album: any PictureAlbum, gallery: PictureGallery) {
        self.album = album
        self.gallery = gallery
        grid.minimumInteritemSpacing = Self.gap
        grid.minimumLineSpacing = Self.gap
        super.init(frame: .zero, collectionViewLayout: grid)
        backgroundColor = .clear
        alwaysBounceVertical = true
        dataSource = self
        delegate = self
        prefetchDataSource = self
        register(LibraryCell.self, forCellWithReuseIdentifier: LibraryCell.id)
        accessibilityIdentifier = "picture-library"
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func show(_ pictures: [Attachment], host: DeviceState?, look: TileView.Look) {
        guard self.pictures != pictures || self.host != host || self.look != look else { return }
        self.pictures = pictures
        self.host = host
        self.look = look
        reloadData()
        setNeedsLayout()
    }

    override func layoutSubviews() {
        let scale = max(1, traitCollection.displayScale)
        let room = bounds.width - Self.gap * (Self.columns - 1)
        let side = (room / Self.columns * scale).rounded(.down) / scale
        if side > 0, grid.itemSize.width != side {
            grid.itemSize = CGSize(width: side, height: side)
        }
        super.layoutSubviews()
        let end = max(
            -adjustedContentInset.top,
            contentSize.height + adjustedContentInset.bottom - bounds.height
        )
        if atEnd, contentOffset.y != end {
            contentOffset.y = end
            super.layoutSubviews()
        }
    }
}

extension LibraryView: UICollectionViewDataSource, UICollectionViewDataSourcePrefetching,
    UICollectionViewDelegate
{
    func collectionView(_ library: UICollectionView, numberOfItemsInSection section: Int) -> Int {
        pictures.count
    }

    func collectionView(
        _ library: UICollectionView,
        cellForItemAt at: IndexPath
    ) -> UICollectionViewCell {
        let cell = dequeueReusableCell(withReuseIdentifier: LibraryCell.id, for: at)
        if let tile = (cell as? LibraryCell)?.tile, let look {
            let picture = pictures[at.item]
            tile.touched = { [weak self] in self?.gallery?.show(picture) }
            tile.includes = album.include.map { include in
                { [weak self] in
                    include(picture)
                    self?.included()
                }
            }
            tile.stand(in: look)
            tile.show(picture, of: album, at: .tile, host: host)
            gallery?.add(tile)
        }
        return cell
    }

    func collectionView(_ library: UICollectionView, prefetchItemsAt places: [IndexPath]) {
        for picture in places.map({ pictures[$0.item] }) {
            Task { [album] in _ = await PictureDrawing.draw(picture, .tile, of: album) }
        }
    }

    func scrollViewWillBeginDragging(_ scroll: UIScrollView) { atEnd = false }
}

private final class LibraryCell: UICollectionViewCell {
    static let id = "picture"
    let tile = TileView()

    override init(frame: CGRect) {
        super.init(frame: frame)
        tile.isNear = true
        tile.frame = contentView.bounds
        tile.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        contentView.addSubview(tile)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }
}
