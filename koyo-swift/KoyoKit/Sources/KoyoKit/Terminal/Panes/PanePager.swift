import KoyoPhone
import SwiftUI
import UIKit

/// UIKit bridge hosting a `PanePagerController` for native horizontal paging.
struct PanePager<
    Pane: Hashable & Sendable,
    Content: View,
    BottomBar: View,
    Toolbar: View
>: UIViewControllerRepresentable {
    let scroll: PaneScroll
    let panes: [Pane]
    let current: Pane
    let bottomBar: BottomBar
    let toolbar: Toolbar
    /// How far above its bottom edge each pane puts the bottom bar, and the toolbar if it has one.
    let barOffset: (Pane) -> CGFloat
    let toolbarOffset: (Pane) -> CGFloat?
    let content: (Pane, Bool) -> Content
    let onSwiping: (Bool) -> Void
    let onLanded: (Pane) -> Void

    @Environment(Phone.self) private var phone: Phone?
    @Environment(Navigator.self) private var navigator: Navigator?
    @Environment(\.liveAnimations) private var liveAnimations
    @Environment(\.windowRoom) private var window

    private var hostedEnvironment: HostedEnvironment {
        HostedEnvironment(
            phone: phone,
            navigator: navigator,
            liveAnimations: liveAnimations,
            window: window
        )
    }

    func makeUIViewController(
        context: Context
    ) -> PanePagerController<Pane, Content, BottomBar, Toolbar> {
        PanePagerController(
            scroll: scroll,
            bottomBar: bottomBar,
            toolbar: toolbar,
            environment: hostedEnvironment
        )
    }

    func updateUIViewController(
        _ controller: PanePagerController<Pane, Content, BottomBar, Toolbar>,
        context: Context
    ) {
        controller.apply(self, environment: hostedEnvironment)
    }

    func sizeThatFits(
        _ proposal: ProposedViewSize,
        uiViewController: PanePagerController<Pane, Content, BottomBar, Toolbar>,
        context: Context
    ) -> CGSize? {
        proposal.replacingUnspecifiedDimensions()
    }
}

/// Horizontal `UIScrollView` that refuses `scrollRectToVisible` so descendant `UITextView` focus
/// or keyboard frame changes can never yank the pager back to an offscreen pane.
private final class PagingScrollView: UIScrollView {
    /// Whether a finger has it, or the momentum one left.
    var isHandled: Bool { isTracking || isDecelerating }

    override func scrollRectToVisible(_ rect: CGRect, animated: Bool) {}
}

/// Hosts each pane in its own isolated child `UIHostingController` inside a native paging
/// `PagingScrollView` and positions the floating `bottomBar` and `toolbar` directly via
/// `UIView.transform` in `scrollViewDidScroll` for zero-overhead 120 Hz swipes.
@MainActor
final class PanePagerController<
    Pane: Hashable & Sendable,
    Content: View,
    BottomBar: View,
    Toolbar: View
>: UIViewController, UIScrollViewDelegate {
    private struct PaneEntry {
        let host: UIHostingController<PaneSlot<Pane, Content>>
        let visibility: PaneVisibility
    }

    private let scrollView = PagingScrollView()
    private let scroll: PaneScroll
    private let barHost: UIHostingController<HostedContent<BottomBar>>
    private var toolbarHost: UIHostingController<HostedContent<Toolbar>>?
    private var toolbarContent: HostedContent<Toolbar>
    private var paneEntries: [Pane: PaneEntry] = [:]
    private var panes: [Pane] = []
    private var current: Pane?
    /// The pane the pager was last told to show that its panes hold. A pane asked for before the
    /// layout holds it, as one a split makes is until the Mac's layout comes, is applied once the
    /// layout brings it, and slid to then.
    private var appliedCurrent: Pane?
    private var visibleRange = 0...0
    private var swiping = false
    private var onSwiping: (Bool) -> Void = { _ in }
    private var onLanded: (Pane) -> Void = { _ in }
    /// Where each pane puts the bottom bar and the toolbar, as the latest update says: read as
    /// they're placed, for the state as it is then, in a layout pass and never in `apply`, where what
    /// changes each frame, as the composer's panel moves, would have every pane updated for it.
    private var barOffset: (Pane) -> CGFloat = { _ in 0 }
    private var toolbarOffset: (Pane) -> CGFloat? = { _ in nil }

    init(
        scroll: PaneScroll,
        bottomBar: BottomBar,
        toolbar: Toolbar,
        environment: HostedEnvironment
    ) {
        self.scroll = scroll
        self.barHost = UIHostingController(
            rootView: HostedContent(environment: environment, bodyView: bottomBar)
        )
        self.toolbarContent = HostedContent(environment: environment, bodyView: toolbar)
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .clear
        view.clipsToBounds = true
        scrollView.delegate = self
        scrollView.isPagingEnabled = true
        scrollView.showsHorizontalScrollIndicator = false
        scrollView.showsVerticalScrollIndicator = false
        scrollView.alwaysBounceVertical = false
        scrollView.contentInsetAdjustmentBehavior = .never
        scrollView.automaticallyAdjustsScrollIndicatorInsets = false
        scrollView.hideEdgeEffects()
        scrollView.delaysContentTouches = false
        scrollView.panGestureRecognizer.maximumNumberOfTouches = 1
        scrollView.backgroundColor = .clear
        scrollView.frame = view.bounds
        scrollView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(scrollView)

        mountOverlay(
            barHost,
            horizontal: [
                barHost.view.centerXAnchor.constraint(equalTo: view.centerXAnchor),
                barHost.view.widthAnchor.constraint(lessThanOrEqualTo: view.widthAnchor),
            ]
        )
        scroll.onOverlaysChanged = { [weak self] in self?.positionOverlaysForCurrentPage() }
        follow(scroll.lens)
    }

    /// Has a finger on the strip slide the pages, through `lens`: this shows them where it says,
    /// and lands on the page they come to rest on, as at the end of a swipe.
    private func follow(_ lens: PaneLens) {
        lens.maySlide = { [weak self, scrollView] in
            self?.swiping == false && !scrollView.isHandled
        }
        lens.onSlide = { [scrollView] place in
            let at = CGPoint(x: place * scrollView.bounds.width, y: 0)
            scrollView.setContentOffset(at, animated: false)
        }
        lens.onLand = { [weak self] in self?.finishScroll() }
    }

    private func mountOverlay<V: View>(
        _ host: UIHostingController<V>,
        below sibling: UIView? = nil,
        horizontal: [NSLayoutConstraint]
    ) {
        host.safeAreaRegions = []
        host.sizingOptions = .intrinsicContentSize
        host.view.backgroundColor = .clear
        host.view.translatesAutoresizingMaskIntoConstraints = false
        addChild(host)
        if let sibling {
            view.insertSubview(host.view, belowSubview: sibling)
        } else {
            view.addSubview(host.view)
        }
        NSLayoutConstraint.activate(
            horizontal + [host.view.bottomAnchor.constraint(equalTo: view.bottomAnchor)]
        )
        host.didMove(toParent: self)
    }

    private func ensureToolbarMounted() {
        guard toolbarHost == nil, isViewLoaded, panes.contains(where: { toolbarOffset($0) != nil })
        else { return }
        let host = UIHostingController(rootView: toolbarContent)
        host.view.accessibilityIdentifier = "pane-toolbar"
        host.view.isHidden = true
        mountOverlay(
            host,
            below: barHost.view,
            horizontal: [
                host.view.leadingAnchor.constraint(equalTo: view.leadingAnchor),
                host.view.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            ]
        )
        toolbarHost = host
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let size = view.bounds.size
        guard size.width > 0, size.height > 0 else { return }
        if layoutPages(in: size) {
            snapToCurrent(in: size)
        }
        positionOverlaysForCurrentPage()
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        setSwiping(false)
        snapToCurrent(in: view.bounds.size)
        scroll.lens.finish()
    }

    func apply(
        _ pager: PanePager<Pane, Content, BottomBar, Toolbar>,
        environment: HostedEnvironment
    ) {
        let previousCurrent = current
        let hadPanes = !panes.isEmpty
        let panesChanged = pager.panes != panes
        let held = pager.panes.contains(pager.current)
        let externalChange = held && pager.current != appliedCurrent
        if held { appliedCurrent = pager.current }
        panes = pager.panes
        if held, panesChanged || externalChange {
            current = pager.current
        }
        onSwiping = pager.onSwiping
        onLanded = pager.onLanded
        barOffset = pager.barOffset
        toolbarOffset = pager.toolbarOffset

        scrollView.isScrollEnabled = pager.panes.count > 1
        scrollView.bounces = pager.panes.count > 1

        let slideFromIndex: Int? =
            if panesChanged, externalChange, !swiping, hadPanes,
                !scrollView.isHandled,
                let previousCurrent, previousCurrent != pager.current
            {
                panes.firstIndex(of: previousCurrent)
            } else {
                nil
            }
        let activeIndex = panes.firstIndex(of: current ?? pager.current) ?? 0
        if let fromIndex = slideFromIndex {
            visibleRange = min(fromIndex, activeIndex)...max(fromIndex, activeIndex)
        } else if panesChanged, !swiping {
            visibleRange = activeIndex...activeIndex
        }
        syncPaneHosts(
            panes: pager.panes,
            panesChanged: panesChanged,
            content: pager.content,
            environment: environment
        )
        barHost.rootView = HostedContent(environment: environment, bodyView: pager.bottomBar)
        toolbarContent = HostedContent(environment: environment, bodyView: pager.toolbar)
        toolbarHost?.rootView = toolbarContent

        let size = view.bounds.size
        guard size.width > 0, size.height > 0 else { return }
        if let fromIndex = slideFromIndex {
            slide(from: fromIndex, to: pager.current, in: size)
        } else if panesChanged {
            layoutPages(in: size)
            if !swiping { snapToCurrent(in: size) }
        } else if externalChange, !scrollView.isHandled {
            scrollTo(pager.current, in: size, animated: true)
        }
        view.setNeedsLayout()
    }

    /// Lays out a newly added pane while holding the scroll position on the previous pane, and
    /// starts sliding to `target` in the same update: the scroll view first moves on the frame
    /// after the one that draws the new pane, so it renders before it moves in, and the slide
    /// waits on no later turn of the main queue, which a busy main thread puts off for seconds.
    private func slide(from fromIndex: Int, to target: Pane, in size: CGSize) {
        layoutPages(in: size)
        let fromX = CGFloat(fromIndex) * size.width
        if abs(scrollView.contentOffset.x - fromX) > 0.5 {
            scrollView.setContentOffset(CGPoint(x: fromX, y: 0), animated: false)
        }
        setPage(CGFloat(fromIndex))
        scrollTo(target, in: size, animated: true)
    }

    private func syncPaneHosts(
        panes: [Pane],
        panesChanged: Bool,
        content: @escaping (Pane, Bool) -> Content,
        environment: HostedEnvironment
    ) {
        if panesChanged {
            let wanted = Set(panes)
            for gone in Set(paneEntries.keys).subtracting(wanted) {
                guard let entry = paneEntries.removeValue(forKey: gone) else { continue }
                entry.host.willMove(toParent: nil)
                entry.host.view.removeFromSuperview()
                entry.host.removeFromParent()
            }
        }
        for (index, pane) in panes.enumerated() {
            if let existing = paneEntries[pane] {
                let shouldShow = visibleRange.contains(index)
                if existing.visibility.visible != shouldShow {
                    existing.visibility.visible = shouldShow
                }
                existing.host.rootView = PaneSlot(
                    pane: pane,
                    visibility: existing.visibility,
                    environment: environment,
                    content: content
                )
            } else {
                let visibility = PaneVisibility(visibleRange.contains(index))
                let made = UIHostingController(
                    rootView: PaneSlot(
                        pane: pane,
                        visibility: visibility,
                        environment: environment,
                        content: content
                    )
                )
                made.safeAreaRegions = []
                made.view.backgroundColor = .clear
                addChild(made)
                scrollView.addSubview(made.view)
                made.didMove(toParent: self)
                paneEntries[pane] = PaneEntry(host: made, visibility: visibility)
            }
        }
    }

    /// Fits every page to `size`, writing only what differs, so the view's every layout pass may
    /// call it: the pages follow the view through each change of size, the keyboard's among them.
    /// Whether the pages' size changed.
    @discardableResult
    private func layoutPages(in size: CGSize) -> Bool {
        let content = CGSize(width: size.width * CGFloat(max(1, panes.count)), height: size.height)
        let resized = scrollView.contentSize != content
        if resized {
            scrollView.contentSize = content
        }
        for (index, pane) in panes.enumerated() {
            guard let host = paneEntries[pane]?.host else { continue }
            let target = CGRect(
                x: CGFloat(index) * size.width,
                y: 0,
                width: size.width,
                height: size.height
            )
            if host.view.frame != target {
                host.view.frame = target
            }
        }
        return resized
    }

    /// Puts the current pane in view at once, its pages laid out at `size`.
    private func snapToCurrent(in size: CGSize) {
        guard let current else { return }
        scrollTo(current, in: size, animated: false)
    }

    private func scrollTo(_ target: Pane, in size: CGSize, animated: Bool) {
        guard let index = panes.firstIndex(of: target), size.width > 0 else { return }
        scroll.lens.stop()
        let targetX = CGFloat(index) * size.width
        if animated, abs(scrollView.contentOffset.x - targetX) > 0.5 {
            let from = Int((scrollView.contentOffset.x / size.width).rounded())
                .clamped(to: 0...(max(0, panes.count - 1)))
            updateVisibility(min(from, index)...max(from, index))
            setSwiping(true)
            scrollView.setContentOffset(CGPoint(x: targetX, y: 0), animated: true)
            return
        }
        if abs(scrollView.contentOffset.x - targetX) > 0.5 {
            scrollView.setContentOffset(CGPoint(x: targetX, y: 0), animated: false)
        }
        updateVisibility(index...index)
        setPage(CGFloat(index))
    }

    private func updateVisibility(_ range: ClosedRange<Int>) {
        guard range != visibleRange else { return }
        visibleRange = range
        for (index, pane) in panes.enumerated() {
            guard let visibility = paneEntries[pane]?.visibility else { continue }
            let shouldShow = range.contains(index)
            if visibility.visible != shouldShow {
                visibility.visible = shouldShow
            }
        }
    }

    private func setPage(_ raw: CGFloat) {
        scroll.setPage(raw, count: panes.count)
        positionOverlays(at: scroll.page)
    }

    private func positionOverlaysForCurrentPage() {
        ensureToolbarMounted()
        let width = scrollView.bounds.width
        let page: CGFloat =
            if panes.count > 1, width > 0 {
                scrollView.contentOffset.x / width
            } else {
                CGFloat(current.flatMap(panes.firstIndex(of:)) ?? 0)
            }
        positionOverlays(at: page)
    }

    private func positionOverlays(at page: CGFloat) {
        let bottom = PaneScroll.interpolate(panes.lazy.map(barOffset), at: page)
        let barTransform = CGAffineTransform(translationX: 0, y: -bottom)
        if barHost.view.transform != barTransform {
            barHost.view.transform = barTransform
        }
        guard let toolbarHost else { return }
        if let placement = PaneScroll.toolbarPlacement(
            panes.lazy.map(toolbarOffset),
            at: page,
            width: scrollView.bounds.width
        ) {
            let toolbarTransform = CGAffineTransform(
                translationX: placement.x,
                y: -placement.bottom
            )
            if toolbarHost.view.transform != toolbarTransform {
                toolbarHost.view.transform = toolbarTransform
            }
            if toolbarHost.view.isHidden { toolbarHost.view.isHidden = false }
        } else if !toolbarHost.view.isHidden {
            toolbarHost.view.isHidden = true
        }
    }

    private func setSwiping(_ now: Bool) {
        guard now != swiping else { return }
        swiping = now
        onSwiping(now)
        guard panes.count > 1 else { return }
        if now {
            scroll.showMap(fadingAfter: false)
        } else {
            scroll.scheduleFade()
        }
    }

    private func finishScroll() {
        setSwiping(false)
        let width = scrollView.bounds.width
        guard width > 0, !panes.isEmpty else { return }
        let index = Int((scrollView.contentOffset.x / width).rounded())
            .clamped(to: 0...(panes.count - 1))
        setPage(CGFloat(index))
        updateVisibility(index...index)
        let landed = panes[index]
        current = landed
        onLanded(landed)
    }

    func scrollViewWillBeginDragging(_ scrollView: UIScrollView) {
        if panes.count > 1 { setSwiping(true) }
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        let width = scrollView.bounds.width
        guard panes.count > 1, width > 0 else { return }
        setPage(scrollView.contentOffset.x / width)
        let page = scroll.page
        updateVisibility(Int(floor(page))...Int(ceil(page)))
    }

    func scrollViewDidEndDragging(_ scrollView: UIScrollView, willDecelerate decelerate: Bool) {
        if !decelerate { finishScroll() }
    }

    func scrollViewDidEndDecelerating(_ scrollView: UIScrollView) {
        finishScroll()
    }

    func scrollViewDidEndScrollingAnimation(_ scrollView: UIScrollView) {
        finishScroll()
    }
}
