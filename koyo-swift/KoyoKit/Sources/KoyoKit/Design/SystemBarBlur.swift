import SwiftUI
import UIKit

/// Shared multi-stop perceptual fade mask for native iOS 26 `UIScrollEdgeEffect` overlays, so
/// edge blurs graduate smoothly across a bounded band instead of ramping abruptly or spilling
/// past the system bar, header, or bottom chrome.
enum EdgeBlurMask {
    enum Edge {
        case top
        case bottom
    }

    private static let curve: [(progress: CGFloat, alpha: CGFloat)] = [
        (0.00, 1.00),
        (0.20, 0.74),
        (0.40, 0.46),
        (0.60, 0.22),
        (0.80, 0.06),
        (1.00, 0.00),
    ]

    private static let topColors: [CGColor] =
        [UIColor.white.cgColor]
        + curve.map { UIColor(white: 1, alpha: $0.alpha).cgColor }
        + [UIColor.clear.cgColor]

    private static let bottomColors: [CGColor] = topColors.reversed()

    static func makeLayer(for edge: Edge) -> CAGradientLayer {
        let layer = CAGradientLayer()
        layer.colors = edge == .top ? topColors : bottomColors
        layer.startPoint = CGPoint(x: 0.5, y: 0)
        layer.endPoint = CGPoint(x: 0.5, y: 1)
        return layer
    }

    static func apply(
        _ edge: Edge,
        to layer: CAGradientLayer,
        in bounds: CGRect,
        solid: CGFloat,
        fade: CGFloat
    ) {
        let height = bounds.height
        guard height > 0 else { return }
        let start = solid.clamped(to: 0...height)
        let end = fade.clamped(to: start...height)
        let span = end - start
        var locations: [NSNumber] = [0]
        switch edge {
        case .top:
            for step in curve {
                locations.append(NSNumber(value: Double((start + span * step.progress) / height)))
            }
        case .bottom:
            for step in curve.reversed() {
                let yFromTop = (height - (start + span * step.progress)).clamped(to: 0...height)
                locations.append(NSNumber(value: Double(yFromTop / height)))
            }
        }
        locations.append(1)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer.frame = bounds
        layer.locations = locations
        CATransaction.commit()
    }
}

/// Always-on native iOS 26 soft top blur (`UIScrollEdgeEffect.Style.soft`) smoothly graduated
/// across the system status-bar safe area (`0 .. safeTop`), so it stays present whether or not
/// content overflows behind it and never spills down into the main view.
struct SystemBarBlur: UIViewRepresentable {
    var active = true

    func makeUIView(context: Context) -> SystemBarBlurView {
        SystemBarBlurView(active: active)
    }

    func updateUIView(_ view: SystemBarBlurView, context: Context) {
        view.apply(active: active)
    }
}

@MainActor
final class SystemBarBlurView: UIView {
    private let scroll = UIScrollView.makeBlurBackdrop(edge: .top, adjustment: .never)
    private let maskLayer = EdgeBlurMask.makeLayer(for: .top)
    private var lastBounds = CGSize.zero
    private var lastSafeTop: CGFloat = -1

    init(active: Bool) {
        super.init(frame: .zero)
        isUserInteractionEnabled = false
        backgroundColor = .clear
        accessibilityElementsHidden = true
        addSubview(scroll)
        layer.mask = maskLayer
        apply(active: active)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func apply(active: Bool) {
        let hidden = !active
        if scroll.topEdgeEffect.isHidden != hidden {
            scroll.topEdgeEffect.isHidden = hidden
        }
    }

    override func safeAreaInsetsDidChange() {
        super.safeAreaInsetsDidChange()
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard bounds.width > 0, bounds.height > 0 else { return }
        if bounds.size != lastBounds {
            lastBounds = bounds.size
            scroll.layoutBlurBackdrop(in: bounds)
        }
        let safeTop = effectiveSafeTop
        if abs(safeTop - lastSafeTop) > 0.5 || maskLayer.frame != bounds {
            lastSafeTop = safeTop
            EdgeBlurMask.apply(
                .top,
                to: maskLayer,
                in: bounds,
                solid: safeTop * 0.25,
                fade: safeTop * 1.12
            )
        }
    }
}

/// Native iOS 26 soft top blur dedicated to views that have a floating navigation header (such as
/// `ChatPage`). Covers the status bar and full header title (`0 .. height`) and masks smoothly to
/// zero right at `height` so it never spills under the header in any circumstance.
struct HeaderEdgeBlur: UIViewControllerRepresentable {
    let height: CGFloat

    func makeUIViewController(context: Context) -> HeaderEdgeBlurController {
        HeaderEdgeBlurController(height: height)
    }

    func updateUIViewController(_ controller: HeaderEdgeBlurController, context: Context) {
        controller.apply(height: height)
    }
}

@MainActor
final class HeaderEdgeBlurController: UIViewController {
    private let nav = UINavigationController()
    private let contentVC = HeaderBlurScrollVC()
    private let maskLayer = EdgeBlurMask.makeLayer(for: .top)
    private var height: CGFloat
    private var lastBounds = CGSize.zero
    private var lastHeight: CGFloat = -1

    init(height: CGFloat) {
        self.height = height
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .clear
        view.isUserInteractionEnabled = false
        view.accessibilityElementsHidden = true

        let appearance = UINavigationBarAppearance()
        appearance.configureWithTransparentBackground()
        nav.navigationBar.standardAppearance = appearance
        nav.navigationBar.scrollEdgeAppearance = appearance
        nav.navigationBar.compactAppearance = appearance
        nav.navigationBar.isUserInteractionEnabled = false
        nav.view.backgroundColor = .clear
        nav.view.isUserInteractionEnabled = false
        nav.setViewControllers([contentVC], animated: false)

        addChild(nav)
        view.addSubview(nav.view)
        nav.didMove(toParent: self)
        view.layer.mask = maskLayer
    }

    func apply(height: CGFloat) {
        guard abs(height - self.height) > 0.5 else { return }
        self.height = height
        view.setNeedsLayout()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let bounds = view.bounds
        guard bounds.width > 0, bounds.height > 0 else { return }
        guard bounds.size != lastBounds || abs(height - lastHeight) > 0.5 else { return }
        lastBounds = bounds.size
        lastHeight = height

        if nav.view.frame != bounds {
            nav.view.frame = bounds
        }
        let targetSafeTop = max(0, height)
        if abs(nav.additionalSafeAreaInsets.top - targetSafeTop) > 0.5 {
            nav.additionalSafeAreaInsets = UIEdgeInsets(
                top: targetSafeTop,
                left: 0,
                bottom: 0,
                right: 0
            )
        }
        contentVC.setActive(height > 0.5)
        EdgeBlurMask.apply(
            .top,
            to: maskLayer,
            in: bounds,
            solid: height * 0.62,
            fade: height
        )
    }
}

@MainActor
private final class HeaderBlurScrollVC: UIViewController {
    private let scroll = UIScrollView.makeBlurBackdrop(edge: .top, adjustment: .always)
    private var lastBounds = CGSize.zero

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .clear
        view.isUserInteractionEnabled = false

        let label = UILabel()
        label.text = " "
        label.font = .preferredFont(forTextStyle: .headline)
        navigationItem.titleView = label
        view.addSubview(scroll)
    }

    func setActive(_ active: Bool) {
        let hidden = !active
        if scroll.topEdgeEffect.isHidden != hidden {
            scroll.topEdgeEffect.isHidden = hidden
        }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let bounds = view.bounds
        guard bounds.width > 0, bounds.height > 0, bounds.size != lastBounds else { return }
        lastBounds = bounds.size
        scroll.layoutBlurBackdrop(in: bounds)
    }
}

extension UIView {
    /// Window-backed top safe-area inset so views inside cleared-safe-area hosts still know the
    /// status-bar height.
    var effectiveSafeTop: CGFloat {
        max(safeAreaInsets.top, window?.safeAreaInsets.top ?? 0)
    }
}

extension UIScrollView {
    /// Creates a non-interactive, transparent scroll view configured to drive a single soft edge
    /// blur.
    static func makeBlurBackdrop(
        edge: UIRectEdge,
        adjustment: ContentInsetAdjustmentBehavior
    ) -> UIScrollView {
        let scroll = UIScrollView()
        scroll.isUserInteractionEnabled = false
        scroll.backgroundColor = .clear
        scroll.contentInsetAdjustmentBehavior = adjustment
        scroll.showsVerticalScrollIndicator = false
        scroll.showsHorizontalScrollIndicator = false
        scroll.scrollsToTop = false
        if edge == .top {
            scroll.topEdgeEffect.style = .soft
            scroll.hideEdgeEffects([.bottom, .left, .right])
        } else {
            scroll.bottomEdgeEffect.style = .soft
            scroll.hideEdgeEffects([.top, .left, .right])
        }
        return scroll
    }

    /// Sizes the scroll view to `bounds` and centers it inside tall virtual content so its edge
    /// effect stays active regardless of real content height behind it.
    func layoutBlurBackdrop(in bounds: CGRect) {
        frame = bounds
        let virtualHeight = max(bounds.height * 3, 2400)
        contentSize = CGSize(width: bounds.width, height: virtualHeight)
        contentOffset = CGPoint(x: 0, y: virtualHeight / 3)
    }

    /// Hides iOS 26 scroll edge effects on every edge in `edges`.
    func hideEdgeEffects(_ edges: UIRectEdge = .all) {
        if edges.contains(.top) { topEdgeEffect.isHidden = true }
        if edges.contains(.bottom) { bottomEdgeEffect.isHidden = true }
        if edges.contains(.left) { leftEdgeEffect.isHidden = true }
        if edges.contains(.right) { rightEdgeEffect.isHidden = true }
    }
}
