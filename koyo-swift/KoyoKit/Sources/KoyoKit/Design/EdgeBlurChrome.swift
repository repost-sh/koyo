import KoyoPhone
import SwiftUI
import UIKit

/// Hosts the overview's floating bottom bar inside Apple's `UIScrollEdgeElementContainerInteraction`
/// over an always-on transparent `UIScrollView`, giving the grid a smoothly graduated bottom blur
/// symmetric with `SystemBarBlur` whether or not cards overflow. Content placed in `above` (such as
/// `OverviewBottom`'s repo label and page dots) sits outside the interaction so its colors render
/// without vibrancy dimming over dark cards.
struct EdgeBlurChrome<Above: View, Bar: View>: UIViewControllerRepresentable {
    let spacing: CGFloat
    let bottomInset: CGFloat
    let showBottomBlur: Bool
    let onHeight: (CGFloat) -> Void
    @ViewBuilder let above: () -> Above
    @ViewBuilder let bar: () -> Bar

    @Environment(Phone.self) private var phone: Phone?
    @Environment(Navigator.self) private var navigator: Navigator?

    func makeUIViewController(context: Context) -> EdgeBlurChromeController<Above, Bar> {
        EdgeBlurChromeController(
            self,
            above: HostedChrome(phone: phone, navigator: navigator, content: above()),
            bar: HostedChrome(phone: phone, navigator: navigator, content: bar())
        )
    }

    func updateUIViewController(
        _ controller: EdgeBlurChromeController<Above, Bar>,
        context: Context
    ) {
        controller.apply(
            self,
            above: HostedChrome(phone: phone, navigator: navigator, content: above()),
            bar: HostedChrome(phone: phone, navigator: navigator, content: bar())
        )
    }
}

private struct HostedChrome<Content: View>: View {
    let phone: Phone?
    let navigator: Navigator?
    let content: Content

    var body: some View {
        content
            .environment(phone)
            .environment(navigator)
    }
}

private final class PassthroughView: UIView {
    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        let hit = super.hitTest(point, with: event)
        return hit === self ? nil : hit
    }
}

@MainActor
final class EdgeBlurChromeController<Above: View, Bar: View>: UIViewController {
    private struct Layout: Equatable {
        let size: CGSize
        let spacing: CGFloat
        let bottomInset: CGFloat
        let aboveHeight: CGFloat
        let barHeight: CGFloat
        let showBottomBlur: Bool
        let safeTop: CGFloat
    }

    private let bottomContainer = UIView()
    private let bottomMask = EdgeBlurMask.makeLayer(for: .bottom)
    private let bottomScroll = UIScrollView.makeBlurBackdrop(edge: .bottom, adjustment: .never)
    private let aboveHost: UIHostingController<HostedChrome<Above>>
    private let barHost: UIHostingController<HostedChrome<Bar>>
    private var spacing: CGFloat
    private var bottomInset: CGFloat
    private var showBottomBlur: Bool
    private var onHeight: (CGFloat) -> Void
    private var lastLayout: Layout?
    private var reportedHeight: CGFloat = 0

    fileprivate init(
        _ chrome: EdgeBlurChrome<Above, Bar>,
        above: HostedChrome<Above>,
        bar: HostedChrome<Bar>
    ) {
        self.aboveHost = UIHostingController(rootView: above)
        self.barHost = UIHostingController(rootView: bar)
        self.spacing = chrome.spacing
        self.bottomInset = chrome.bottomInset
        self.showBottomBlur = chrome.showBottomBlur
        self.onHeight = chrome.onHeight
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func loadView() {
        view = PassthroughView()
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .clear

        bottomContainer.backgroundColor = .clear
        bottomContainer.isUserInteractionEnabled = false
        bottomContainer.layer.mask = bottomMask
        view.addSubview(bottomContainer)
        bottomContainer.addSubview(bottomScroll)

        mount(aboveHost)
        mount(barHost)

        let interaction = UIScrollEdgeElementContainerInteraction()
        interaction.scrollView = bottomScroll
        interaction.edge = .bottom
        barHost.view.addInteraction(interaction)
    }

    fileprivate func apply(
        _ chrome: EdgeBlurChrome<Above, Bar>,
        above: HostedChrome<Above>,
        bar: HostedChrome<Bar>
    ) {
        aboveHost.rootView = above
        barHost.rootView = bar
        self.onHeight = chrome.onHeight
        let changed =
            abs(chrome.spacing - self.spacing) > 0.5
            || abs(chrome.bottomInset - self.bottomInset) > 0.5
            || chrome.showBottomBlur != self.showBottomBlur
        self.spacing = chrome.spacing
        self.bottomInset = chrome.bottomInset
        self.showBottomBlur = chrome.showBottomBlur
        if changed {
            view.setNeedsLayout()
        }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let size = view.bounds.size
        guard size.width > 0, size.height > 0 else { return }
        let fit = CGSize(width: size.width, height: .greatestFiniteMagnitude)
        let aboveHeight = aboveHost.sizeThatFits(in: fit).height
        let barHeight = barHost.sizeThatFits(in: fit).height
        let combinedHeight = aboveHeight > 0.5 ? aboveHeight + spacing + barHeight : barHeight
        if abs(combinedHeight - reportedHeight) > 0.5 {
            reportedHeight = combinedHeight
            let notify = onHeight
            Task { @MainActor in notify(combinedHeight) }
        }
        let safeTop = view.effectiveSafeTop
        let current = Layout(
            size: size,
            spacing: spacing,
            bottomInset: bottomInset,
            aboveHeight: aboveHeight,
            barHeight: barHeight,
            showBottomBlur: showBottomBlur,
            safeTop: safeTop
        )
        guard current != lastLayout else { return }
        let sizeChanged = current.size != lastLayout?.size
        lastLayout = current

        let barBottom = barHeight + bottomInset
        if sizeChanged {
            bottomContainer.frame = view.bounds
            bottomScroll.layoutBlurBackdrop(in: bottomContainer.bounds)
        }
        if bottomScroll.bottomEdgeEffect.isHidden != !showBottomBlur {
            bottomScroll.bottomEdgeEffect.isHidden = !showBottomBlur
        }
        if bottomScroll.contentInset.bottom != barBottom {
            bottomScroll.contentInset = UIEdgeInsets(top: 0, left: 0, bottom: barBottom, right: 0)
        }
        barHost.view.frame = CGRect(
            x: 0,
            y: size.height - barBottom,
            width: size.width,
            height: barHeight
        )
        aboveHost.view.frame = CGRect(
            x: 0,
            y: barHost.view.frame.minY - (aboveHeight > 0.5 ? spacing + aboveHeight : 0),
            width: size.width,
            height: aboveHeight
        )
        if showBottomBlur {
            let fadeHeight = min(barBottom, max(bottomInset + 24, safeTop * 1.12))
            EdgeBlurMask.apply(
                .bottom,
                to: bottomMask,
                in: bottomContainer.bounds,
                solid: fadeHeight * 0.22,
                fade: fadeHeight
            )
        }
    }

    private func mount<V: View>(_ child: UIHostingController<V>) {
        child.safeAreaRegions = []
        child.sizingOptions = .intrinsicContentSize
        child.view.backgroundColor = .clear
        addChild(child)
        view.addSubview(child.view)
        child.didMove(toParent: self)
    }
}
