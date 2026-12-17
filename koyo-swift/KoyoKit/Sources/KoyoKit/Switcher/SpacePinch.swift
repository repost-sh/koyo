import SwiftUI
import UIKit

/// A two-finger pinch over the zoom space (`TabSpace`), attached directly to the enclosing view
/// controller's UIKit view so two fingers over any surface — cards with buttons and context menus,
/// scroll views, headers, empty canvas, or deck cards — recognize immediately, while single-finger
/// touches pass straight through without delay or buffering.
struct SpacePinch: UIViewRepresentable, Equatable {
    let space: Space
    let enabled: Bool
    let display: Binding<HomeDisplay>

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.space === rhs.space && lhs.enabled == rhs.enabled
    }

    func makeUIView(context: Context) -> PinchAnchorView {
        PinchAnchorView(pinch: self)
    }

    func updateUIView(_ view: PinchAnchorView, context: Context) {
        view.update(self)
    }

    static func dismantleUIView(_ view: PinchAnchorView, coordinator: ()) {
        view.teardown()
    }
}

/// Invisible full-space anchor view that owns `SpacePinch`'s `UIPinchGestureRecognizer`, attaches
/// it to the enclosing `UIViewController`'s view so it sits above SwiftUI card buttons and context
/// menus while staying isolated from presented sheets, and scopes hit-testing and coordinates to
/// its own bounds.
final class PinchAnchorView: UIView, UIGestureRecognizerDelegate {
    private var pinch: SpacePinch
    private let recognizer = UIPinchGestureRecognizer()
    private var started = false
    private var startLocation = CGPoint.zero

    init(pinch: SpacePinch) {
        self.pinch = pinch
        super.init(frame: .zero)
        backgroundColor = .clear
        isUserInteractionEnabled = false
        recognizer.addTarget(self, action: #selector(handle(_:)))
        recognizer.delegate = self
        recognizer.isEnabled = pinch.enabled
        pinch.space.captureSnapshot = { [weak self] in self?.captureHost() }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func update(_ pinch: SpacePinch) {
        self.pinch = pinch
        pinch.space.captureSnapshot = { [weak self] in self?.captureHost() }
        if recognizer.isEnabled != pinch.enabled {
            recognizer.isEnabled = pinch.enabled
        }
        if recognizer.view == nil, window != nil {
            attach(to: hostView)
        }
    }

    func detach() {
        recognizer.view?.removeGestureRecognizer(recognizer)
        started = false
    }

    func teardown() {
        pinch.space.captureSnapshot = nil
        detach()
    }

    private func captureHost() -> SpaceSnapshot? {
        guard let target = hostView, target.bounds.width > 0, target.bounds.height > 0,
            let view = target.snapshotView(afterScreenUpdates: false)
        else { return nil }
        return SpaceSnapshot(view: view)
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        attach(to: hostView)
    }

    override func didMoveToSuperview() {
        super.didMoveToSuperview()
        if window != nil { attach(to: hostView) }
    }

    /// The nearest enclosing view controller's root view while in a window, scoping the pinch to
    /// `TabSpace` without intercepting presented sheets or popovers.
    private var hostView: UIView? {
        guard window != nil else { return nil }
        var responder: UIResponder? = next
        while let current = responder {
            if let controller = current as? UIViewController {
                return controller.view
            }
            responder = current.next
        }
        return superview
    }

    private func attach(to view: UIView?) {
        guard recognizer.view !== view else { return }
        detach()
        view?.addGestureRecognizer(recognizer)
    }

    @objc private func handle(_ recognizer: UIPinchGestureRecognizer) {
        switch recognizer.state {
        case .began:
            started = false
            startLocation = recognizer.location(in: self)
            fallthrough
        case .changed:
            if !started {
                guard abs(recognizer.scale - 1) >= Zoom.pinchDeadzone else { return }
                started = true
                if pinch.space.begin(at: startLocation, opening: recognizer.scale > 1) {
                    pinch.display.wrappedValue = .overview
                }
            }
            pinch.space.change(to: recognizer.scale)
        case .ended:
            if started {
                started = false
                pinch.space.end(at: recognizer.scale, velocity: recognizer.velocity)
            }
        case .cancelled, .failed:
            if started {
                started = false
                pinch.space.pinchTakenAway()
            }
        case .possible:
            break
        @unknown default:
            break
        }
    }

    override func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
        guard gestureRecognizer === recognizer else {
            return super.gestureRecognizerShouldBegin(gestureRecognizer)
        }
        return bounds.contains(gestureRecognizer.location(in: self))
    }

    /// Allows simultaneous recognition with child buttons, context menus, and scroll views while
    /// excluding single-touch pans (`DeckSwipe`, `TerminalView`'s scroller, and single-finger
    /// horizontal pane swipes) so swipes never contend with pinch.
    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldRecognizeSimultaneouslyWith otherGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        if let pan = otherGestureRecognizer as? UIPanGestureRecognizer,
            pan.maximumNumberOfTouches == 1 || pan.numberOfTouches == 1
        {
            return false
        }
        return true
    }
}
