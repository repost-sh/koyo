import KoyoPhone
import KoyoWire
import SwiftUI
import UIKit

/// The album's pictures in a strip under the one open, as Photos has them: the one that shows in the
/// middle, wider than the rest; a touch on another goes to it, and dragging the strip goes through
/// them as they pass the middle.
struct PictureStrip: UIViewRepresentable {
    let pictures: [Attachment]
    let album: any PictureAlbum
    let current: String
    /// Goes to the picture of that name.
    let go: (String) -> Void
    /// Whether it's being dragged, and going through its pictures.
    @Binding var passing: Bool

    static let height: CGFloat = 44

    func makeUIView(context: Context) -> StripView { StripView(album: album) }

    func updateUIView(_ strip: StripView, context: Context) {
        strip.go = go
        strip.passing = { passing = $0 }
        strip.show(pictures, at: current)
    }
}

final class StripView: UICollectionView {
    var go: (String) -> Void = { _ in }
    var passing: (Bool) -> Void = { _ in }
    private let album: any PictureAlbum
    private let line = StripLayout()
    private var pictures: [Attachment] = []
    private var current: String?
    /// Whether a finger moves it, or it goes on from one.
    private var dragged = false

    init(album: any PictureAlbum) {
        self.album = album
        super.init(frame: .zero, collectionViewLayout: line)
        backgroundColor = .clear
        showsHorizontalScrollIndicator = false
        contentInsetAdjustmentBehavior = .never
        decelerationRate = .fast
        dataSource = self
        delegate = self
        register(StripCell.self, forCellWithReuseIdentifier: StripCell.id)
        accessibilityIdentifier = "picture-strip"
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    /// Shows `pictures`, the one called `picture` in the middle unless it's dragged.
    func show(_ pictures: [Attachment], at picture: String) {
        let changed = self.pictures != pictures
        guard changed || current != picture else { return }
        let first = current == nil
        current = picture
        if changed {
            self.pictures = pictures
            reloadData()
        }
        if !dragged { settle(animated: !first && !changed) }
    }

    override func layoutSubviews() {
        let inset = (bounds.width - StripLayout.narrow) / 2
        if inset > 0, contentInset.left != inset {
            contentInset = UIEdgeInsets(top: 0, left: inset, bottom: 0, right: inset)
            settle(animated: false)
        }
        super.layoutSubviews()
    }

    private var at: Int? { pictures.firstIndex { $0.id == current } }

    /// Stands with the picture that shows in the middle, wide.
    private func settle(animated: Bool) {
        guard bounds.width > 0, let at else { return }
        let stand = { [self] in
            line.wide = at
            contentOffset.x = StripLayout.middle(of: at) - bounds.width / 2
            layoutIfNeeded()
            markShown()
        }
        guard animated else { return stand() }
        UIView.animate(
            springDuration: 0.3,
            bounce: 0,
            options: [.allowUserInteraction, .beginFromCurrentState],
            animations: stand
        )
    }

    private func markShown() {
        for case let cell as StripCell in visibleCells { cell.shows = cell.name == current }
    }

    private func ended() {
        guard dragged else { return }
        dragged = false
        passing(false)
        settle(animated: true)
    }
}

extension StripView: UICollectionViewDataSource, UICollectionViewDelegate {
    func collectionView(_ strip: UICollectionView, numberOfItemsInSection section: Int) -> Int {
        pictures.count
    }

    func collectionView(
        _ strip: UICollectionView,
        cellForItemAt at: IndexPath
    ) -> UICollectionViewCell {
        let cell = dequeueReusableCell(withReuseIdentifier: StripCell.id, for: at)
        if let shown = cell as? StripCell {
            let picture = pictures[at.item]
            shown.show(picture, of: album) { [weak self] in self?.go(picture.id) }
            shown.shows = picture.id == current
        }
        return cell
    }

    func scrollViewWillBeginDragging(_ scroll: UIScrollView) {
        dragged = true
        passing(true)
        UIView.animate(springDuration: 0.2, bounce: 0, options: .allowUserInteraction) {
            self.line.wide = nil
            self.layoutIfNeeded()
        }
    }

    func scrollViewDidScroll(_ scroll: UIScrollView) {
        guard dragged, !pictures.isEmpty else { return }
        let middle = StripLayout.nearest(to: contentOffset.x + bounds.width / 2)
        let passed = pictures[middle.clamped(to: 0...pictures.count - 1)].id
        guard passed != current else { return }
        current = passed
        markShown()
        go(passed)
    }

    func scrollViewWillEndDragging(
        _ scroll: UIScrollView,
        withVelocity velocity: CGPoint,
        targetContentOffset target: UnsafeMutablePointer<CGPoint>
    ) {
        let at = StripLayout.nearest(to: target.pointee.x + bounds.width / 2)
        let stop = at.clamped(to: 0...max(0, pictures.count - 1))
        target.pointee.x = StripLayout.middle(of: stop) - bounds.width / 2
    }

    func scrollViewDidEndDragging(_ scroll: UIScrollView, willDecelerate goesOn: Bool) {
        if !goesOn { ended() }
    }

    func scrollViewDidEndDecelerating(_ scroll: UIScrollView) { ended() }
}

/// Lays a strip's pictures side by side, each as narrow as the rest but for one wide: the others make
/// room for it to each side, so where each one's middle is stays while another becomes the wide one.
private final class StripLayout: UICollectionViewLayout {
    static let narrow: CGFloat = 30
    private static let gap: CGFloat = 3
    private static let step = narrow + gap
    /// The room the wide one takes to each side of a narrow one's.
    private static let room = (PictureStrip.height - narrow) / 2 + 8

    var wide: Int? {
        didSet { if wide != oldValue { invalidateLayout() } }
    }

    static func middle(of at: Int) -> CGFloat { CGFloat(at) * step + narrow / 2 }

    static func nearest(to x: CGFloat) -> Int { Int(((x - narrow / 2) / step).rounded()) }

    private var count: Int {
        guard let strip = collectionView, strip.numberOfSections > 0 else { return 0 }
        return strip.numberOfItems(inSection: 0)
    }

    override var collectionViewContentSize: CGSize {
        CGSize(width: max(0, CGFloat(count) * Self.step - Self.gap), height: PictureStrip.height)
    }

    override func layoutAttributesForElements(
        in sight: CGRect
    ) -> [UICollectionViewLayoutAttributes]? {
        let last = count - 1
        guard last >= 0 else { return [] }
        let from = Self.nearest(to: sight.minX - Self.room).clamped(to: 0...last)
        let to = Self.nearest(to: sight.maxX + Self.room).clamped(to: 0...last)
        return (from...to).compactMap {
            layoutAttributesForItem(at: IndexPath(item: $0, section: 0))
        }
    }

    override func layoutAttributesForItem(
        at place: IndexPath
    ) -> UICollectionViewLayoutAttributes? {
        let shown = UICollectionViewLayoutAttributes(forCellWith: place)
        let isWide = place.item == wide
        let aside = wide.map { place.item < $0 ? -Self.room : place.item > $0 ? Self.room : 0 }
        shown.size = CGSize(
            width: isWide ? PictureStrip.height : Self.narrow,
            height: PictureStrip.height
        )
        shown.center = CGPoint(
            x: Self.middle(of: place.item) + (aside ?? 0),
            y: PictureStrip.height / 2
        )
        return shown
    }
}

/// A picture of the strip's.
private final class StripCell: UICollectionViewCell {
    static let id = "picture"
    private static let look = TileView.Look(
        ground: UIColor(white: 1, alpha: 0.1),
        symbol: UIColor(white: 1, alpha: 0.5),
        line: .clear,
        corners: 4
    )
    private let tile = TileView()

    var name: String? { tile.picture?.id }
    var shows = false {
        didSet {
            guard shows != oldValue else { return }
            tile.accessibilityTraits = shows ? [.button, .selected] : .button
        }
    }

    override init(frame: CGRect) {
        super.init(frame: frame)
        tile.isNear = true
        tile.stand(in: Self.look)
        tile.accessibilityIdentifier = "strip-picture"
        tile.frame = contentView.bounds
        tile.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        contentView.addSubview(tile)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func show(_ picture: Attachment, of album: any PictureAlbum, touched: @escaping () -> Void) {
        tile.touched = touched
        tile.show(picture, of: album, at: .small, host: nil)
    }
}
