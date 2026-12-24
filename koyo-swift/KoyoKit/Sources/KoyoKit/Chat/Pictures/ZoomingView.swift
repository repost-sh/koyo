import UIKit

/// A picture that fits the screen and zooms as Photos' do: a pinch about the fingers, two touches
/// in to where they are and out again; zoomed, a drag moves it about, and at its edge goes on to
/// what's round it; not zoomed, every drag is what's round it's, which a swipe goes along and a
/// drag down closes.
final class ZoomingView: UIScrollView, UIScrollViewDelegate {
    private static let closest: CGFloat = 5
    private static let touched: CGFloat = 2.5
    /// Told whether it's zoomed, as that changes.
    var zoomed: (Bool) -> Void = { _ in }
    /// Told of one touch, once it's sure not to be the first of two.
    var touched: () -> Void = {}
    private let image = UIImageView()
    /// The room the picture was last laid out in: zoomed out again only as that changes.
    private var laidOut = CGSize.zero

    init() {
        super.init(frame: .zero)
        delegate = self
        maximumZoomScale = Self.closest
        isScrollEnabled = false
        showsHorizontalScrollIndicator = false
        showsVerticalScrollIndicator = false
        contentInsetAdjustmentBehavior = .never
        image.contentMode = .scaleAspectFit
        image.isAccessibilityElement = true
        image.accessibilityTraits = .image
        addSubview(image)
        let twice = UITapGestureRecognizer(target: self, action: #selector(touchedTwice))
        twice.numberOfTapsRequired = 2
        addGestureRecognizer(twice)
        let once = UITapGestureRecognizer(target: self, action: #selector(touchedOnce))
        once.require(toFail: twice)
        addGestureRecognizer(once)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    /// Shows `picture`; the same one at another size takes its place as it stands, zoomed or not.
    func show(_ picture: UIImage, named name: String) {
        image.accessibilityLabel = name
        guard image.image !== picture else { return }
        let before = image.image?.size
        image.image = picture
        if let before, before.isShaped(as: picture.size) { return }
        laidOut = .zero
        setNeedsLayout()
    }

    func clear() {
        zoomOut()
        image.image = nil
        laidOut = .zero
    }

    func zoomOut() {
        if zoomScale != 1 { zoomScale = 1 }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        if laidOut != bounds.size, let size = image.image?.size, bounds.width > 0 {
            laidOut = bounds.size
            zoomScale = 1
            image.frame = CGRect(origin: .zero, size: size.fitting(bounds.size))
            contentSize = image.frame.size
        }
        centre()
    }

    func viewForZooming(in scrollView: UIScrollView) -> UIView? { image }

    func scrollViewDidZoom(_ scrollView: UIScrollView) {
        let now = zoomScale > minimumZoomScale
        if isScrollEnabled != now {
            isScrollEnabled = now
            zoomed(now)
        }
        centre()
    }

    /// Keeps a picture smaller than the screen, across or up, in its middle.
    private func centre() {
        let across = max(0, (bounds.width - contentSize.width) / 2)
        let up = max(0, (bounds.height - contentSize.height) / 2)
        let inset = UIEdgeInsets(top: up, left: across, bottom: up, right: across)
        if contentInset != inset { contentInset = inset }
    }

    @objc private func touchedOnce() { touched() }

    @objc private func touchedTwice(_ touch: UITapGestureRecognizer) {
        guard zoomScale == 1 else {
            setZoomScale(1, animated: true)
            return
        }
        let at = touch.location(in: image)
        let size = CGSize(width: bounds.width / Self.touched, height: bounds.height / Self.touched)
        let origin = CGPoint(x: at.x - size.width / 2, y: at.y - size.height / 2)
        zoom(to: CGRect(origin: origin, size: size), animated: true)
    }
}

extension CGSize {
    /// Whether this is the same shape as `other`, a copy of the same picture at another size.
    fileprivate func isShaped(as other: CGSize) -> Bool {
        abs(width * other.height - height * other.width) < 0.02 * width * other.height
    }
}
