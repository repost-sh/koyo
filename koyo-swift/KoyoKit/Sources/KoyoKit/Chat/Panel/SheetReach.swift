import SwiftUI
import UIKit

extension View {
    /// Calls `report` with how far up from the screen's bottom the top of the sheet this fills is
    /// drawn, each frame it moves: as UIKit slides it in, along with a finger, and away, which the
    /// sheet's own size and place don't say until they're over. 0 once it's gone.
    func sheetReach(_ report: @escaping (CGFloat) -> Void) -> some View {
        modifier(SheetReach(report: report))
    }
}

private struct SheetReach: ViewModifier {
    let report: (CGFloat) -> Void
    /// Where the sheet is or goes to, which changes as it starts to move.
    @State private var place = CGRect.zero

    func body(content: Content) -> some View {
        content
            .background {
                ReachReader(place: place, report: report)
                    .ignoresSafeArea()
            }
            .onGeometryChange(for: CGRect.self) {
                $0.frame(in: .global)
            } action: {
                place = $0
            }
    }
}

private struct ReachReader: UIViewRepresentable {
    let place: CGRect
    let report: (CGFloat) -> Void

    func makeUIView(context: Context) -> ReachView {
        let view = ReachView()
        view.isUserInteractionEnabled = false
        return view
    }

    func updateUIView(_ view: ReachView, context: Context) {
        view.report = report
        view.follow(place)
    }
}

/// Reads where its own top is drawn each frame, from as it's shown or its place changes until it
/// has come to rest. What it reports is drawn a frame or two after it's read, so while the sheet
/// goes up it says where the sheet will be by then, and what rides on it isn't covered.
private final class ReachView: UIView {
    /// How many frames it's still for before it's taken to rest: the sheet starts to move a few
    /// after its place changes.
    private static let rest = 30
    /// How many frames ahead it says a rising sheet is.
    private static let ahead: CGFloat = 2

    var report: (CGFloat) -> Void = { _ in }
    private var link: CADisplayLink?
    private var place = CGRect.zero
    private var last: CGFloat = 0
    private var still = 0

    override func didMoveToWindow() {
        super.didMoveToWindow()
        link?.invalidate()
        link = nil
        guard window != nil else {
            report(0)
            return
        }
        link = .running(atLeast: 80) { [weak self] in self?.read() }
        still = 0
    }

    /// Reads on from now, its place having changed to `place`.
    func follow(_ place: CGRect) {
        guard place != self.place else { return }
        self.place = place
        still = 0
        link?.isPaused = false
    }

    private func read() {
        guard let window, let drawn = layer.presentation(),
            let screen = window.layer.presentation()
        else { return }
        let reach = window.bounds.height - drawn.convert(CGPoint.zero, to: screen).y
        guard abs(reach - last) > 0.05 else {
            still += 1
            link?.isPaused = still > Self.rest
            return
        }
        let place = window.bounds.height - convert(CGPoint.zero, to: window).y
        report(min(max(place, reach), reach + Self.ahead * max(0, reach - last)))
        last = reach
        still = 0
    }
}
