import KoyoPhone
import UIKit

/// Two fingers pinching a `TerminalView`: its font grows and shrinks under them, a whole point at
/// a time, for that terminal alone (`TerminalSession.fontSize`), each size it comes to felt and
/// heard as each row of a system picker is, and shown over the terminal (`FontSizing`).
@MainActor
final class TerminalPinch: NSObject, @MainActor UIGestureRecognizerDelegate {
    private weak var view: TerminalView?
    private let session: TerminalSession
    private let input: TerminalInput
    private let sizing: FontSizing
    private let gesture = UIPinchGestureRecognizer()
    private let feel: UISelectionFeedbackGenerator
    private var pinch: FontPinch?

    init(
        view: TerminalView,
        session: TerminalSession,
        input: TerminalInput,
        sizing: FontSizing
    ) {
        self.view = view
        self.session = session
        self.input = input
        self.sizing = sizing
        feel = UISelectionFeedbackGenerator(view: view)
        super.init()
        gesture.delegate = self
        gesture.addTarget(self, action: #selector(pinched(_:)))
        view.addGestureRecognizer(gesture)
    }

    func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
        view.map { !$0.selecting } ?? false
    }

    /// A second finger joining a scroll under way turns it into a pinch.
    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldRecognizeSimultaneouslyWith otherGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        view?.scrolls(with: otherGestureRecognizer) ?? false
    }

    @objc private func pinched(_ gesture: UIPinchGestureRecognizer) {
        switch gesture.state {
        case .began:
            guard let view else { return }
            pinch = FontPinch(from: view.beginPinch())
            if input.haptics { feel.prepare() }
            TickSound.prepare()
            sizing.begin()
        case .changed:
            guard let size = pinch?.spread(to: gesture.scale) else { return }
            session.fontSize = size
            if input.haptics {
                feel.selectionChanged(at: gesture.location(in: view))
                feel.prepare()
            }
            TickSound.play()
        case .ended, .cancelled, .failed:
            pinch = nil
            sizing.end()
        default:
            break
        }
    }
}
