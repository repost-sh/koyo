import KoyoPhone
import KoyoWire
import SwiftUI
import UIKit

/// The viewer's pages, a picture each, side by side in a scroll that stops at each, as Photos' does:
/// it makes the few pages in sight or next to be and uses them again, however many pictures a chat
/// has.
struct PicturePager: UIViewRepresentable {
    let pictures: [Attachment]
    let album: any PictureAlbum
    /// The picture that shows, by the host's name for it.
    let current: String
    /// The state its host is in: a picture that couldn't be read is asked for again as that changes.
    let host: DeviceState?
    /// Whether the strip goes through the pictures: one it only passes isn't drawn whole.
    let passing: Bool
    /// Told the picture that shows, as a swipe goes to it, and whether it's zoomed.
    let went: (String) -> Void
    let zoomed: (Bool) -> Void
    /// Told of a touch on the picture.
    let touched: () -> Void

    func makeUIView(context: Context) -> PagerView { PagerView(album: album) }

    func updateUIView(_ pager: PagerView, context: Context) {
        pager.went = went
        pager.zoomed = zoomed
        pager.touched = touched
        pager.passing = passing
        pager.show(pictures, at: current)
        pager.host = host
    }
}

final class PagerView: UIView, UICollectionViewDataSource, UICollectionViewDelegate {
    /// The room between two pages, which shows only as one goes to the next.
    fileprivate static let gap: CGFloat = 20

    var went: (String) -> Void = { _ in }
    var zoomed: (Bool) -> Void = { _ in }
    var touched: () -> Void = {}
    var passing = false
    var host: DeviceState? {
        didSet {
            guard host != oldValue else { return }
            for case let page as PageCell in pages.visibleCells { page.load(after: .zero) }
        }
    }

    private let album: any PictureAlbum
    private var pictures: [Attachment] = []
    private var current: String?
    private let layout = UICollectionViewFlowLayout()
    private let pages: UICollectionView

    init(album: any PictureAlbum) {
        self.album = album
        layout.scrollDirection = .horizontal
        layout.minimumLineSpacing = 0
        pages = UICollectionView(frame: .zero, collectionViewLayout: layout)
        super.init(frame: .zero)
        clipsToBounds = true
        pages.isPagingEnabled = true
        pages.showsHorizontalScrollIndicator = false
        pages.contentInsetAdjustmentBehavior = .never
        pages.backgroundColor = .clear
        pages.dataSource = self
        pages.delegate = self
        pages.register(PageCell.self, forCellWithReuseIdentifier: PageCell.id)
        addSubview(pages)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    /// Shows `pictures` at the one called `picture`, staying where it is when that's the one it
    /// shows.
    func show(_ pictures: [Attachment], at picture: String) {
        let changed = self.pictures != pictures
        if let current, current != picture, !pictures.contains(where: { $0.id == current }) {
            let fade = UIView.AnimationOptions.transitionCrossDissolve
            UIView.transition(with: pages, duration: 0.25, options: fade, animations: nil)
        }
        if changed {
            self.pictures = pictures
            pages.reloadData()
        }
        guard changed || current != picture else { return }
        current = picture
        settle()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let page = CGSize(width: bounds.width + Self.gap, height: bounds.height)
        guard page != layout.itemSize, bounds.width > 0 else { return }
        layout.itemSize = page
        pages.frame = CGRect(origin: .zero, size: page)
        pages.layoutIfNeeded()
        settle()
    }

    /// Stands at the page of the picture that shows.
    private func settle() {
        guard layout.itemSize.width > Self.gap, bounds.width > 0,
            let at = pictures.firstIndex(where: { $0.id == current })
        else { return }
        pages.layoutIfNeeded()
        pages.contentOffset = CGPoint(x: CGFloat(at) * layout.itemSize.width, y: 0)
    }

    func collectionView(_ pages: UICollectionView, numberOfItemsInSection section: Int) -> Int {
        pictures.count
    }

    func collectionView(
        _ pages: UICollectionView,
        cellForItemAt at: IndexPath
    ) -> UICollectionViewCell {
        let cell = pages.dequeueReusableCell(withReuseIdentifier: PageCell.id, for: at)
        if let page = cell as? PageCell {
            page.zoomed = { [weak self] in self?.zoomed($0) }
            page.touched = { [weak self] in self?.touched() }
            page.show(pictures[at.item], of: album, after: passing ? PageCell.stays : .zero)
        }
        return cell
    }

    func collectionView(
        _ pages: UICollectionView,
        didEndDisplaying cell: UICollectionViewCell,
        forItemAt at: IndexPath
    ) {
        (cell as? PageCell)?.zoomOut()
    }

    func scrollViewDidScroll(_ scroll: UIScrollView) {
        guard scroll.isTracking || scroll.isDecelerating, layout.itemSize.width > Self.gap else {
            return
        }
        let at = Int((scroll.contentOffset.x / layout.itemSize.width).rounded())
        guard pictures.indices.contains(at), pictures[at].id != current else { return }
        current = pictures[at].id
        went(pictures[at].id)
    }
}

/// One picture of the viewer's: at once when it's ready, else as its tile draws it until it's read
/// from the chat's host and drawn whole.
private final class PageCell: UICollectionViewCell {
    static let id = "page"
    /// How long a page the strip goes to stays before its picture is drawn whole.
    static let stays = Duration.milliseconds(60)

    var zoomed: (Bool) -> Void = { _ in }
    var touched: () -> Void = {}
    private let zooming = ZoomingView()
    private let waiting = UIActivityIndicatorView(style: .medium)
    private let unread = UIContentUnavailableView(configuration: .empty())
    private var picture: Attachment?
    private var album: (any PictureAlbum)?
    private var loading: Task<Void, Never>?

    override init(frame: CGRect) {
        super.init(frame: frame)
        waiting.color = .white
        for view in [zooming, waiting, unread] { contentView.addSubview(view) }
        zooming.zoomed = { [weak self] in self?.zoomed($0) }
        zooming.touched = { [weak self] in self?.touched() }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func layoutSubviews() {
        super.layoutSubviews()
        let page = CGRect(x: 0, y: 0, width: bounds.width - PagerView.gap, height: bounds.height)
        zooming.frame = page
        unread.frame = page
        waiting.center = CGPoint(x: page.midX, y: page.midY)
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        loading?.cancel()
        loading = nil
        picture = nil
        zooming.clear()
    }

    func zoomOut() { zooming.zoomOut() }

    func show(_ picture: Attachment, of album: any PictureAlbum, after wait: Duration) {
        self.picture = picture
        self.album = album
        unread.isHidden = true
        draw(PictureDrawing.best(picture.id))
        load(after: wait)
    }

    /// Has the picture drawn whole once it's stayed for `wait`, unless it is or is on its way.
    func load(after wait: Duration) {
        guard loading == nil, let picture, let album else { return }
        guard PictureDrawing.kept(picture.id, .whole) == nil else { return }
        loading = Task { [weak self] in
            defer { if !Task.isCancelled { self?.loading = nil } }
            guard (try? await Task.sleep(for: wait)) != nil else { return }
            let drawn = await PictureDrawing.draw(picture, .whole, of: album)
            guard !Task.isCancelled, let self else { return }
            if drawn != nil || PictureDrawing.best(picture.id) == nil { draw(drawn) }
            if drawn == nil { sayUnread() }
        }
    }

    private func draw(_ drawn: UIImage?) {
        if let drawn, let picture {
            zooming.show(drawn, named: picture.called)
            waiting.stopAnimating()
            unread.isHidden = true
        } else {
            waiting.startAnimating()
        }
    }

    /// Says the picture couldn't be read, where there's nothing of it to show.
    private func sayUnread() {
        guard let picture, PictureDrawing.best(picture.id) == nil else { return }
        waiting.stopAnimating()
        var says = UIContentUnavailableConfiguration.empty()
        says.image = UIImage(systemName: picture.symbol)
        says.text = Words.pictureUnread
        unread.configuration = says
        unread.isHidden = false
    }
}
