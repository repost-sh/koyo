import SwiftUI

/// A finger on a control from the moment it's down, wherever it goes, until it lifts or is taken
/// away, and where it is in the control as that was when it came down. It takes the finger from what
/// scrolls under the control.
struct FingerGesture: UIGestureRecognizerRepresentable {
    let touched: (UIGestureRecognizer.State, CGPoint) -> Void

    func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator {
        Coordinator()
    }

    func makeUIGestureRecognizer(context: Context) -> UILongPressGestureRecognizer {
        let press = UILongPressGestureRecognizer()
        press.minimumPressDuration = 0
        press.allowableMovement = .greatestFiniteMagnitude
        return press
    }

    /// The control's place in the window is asked for once, as the finger comes down: SwiftUI stops
    /// the app when it's asked for in a control that has since left.
    func handleUIGestureRecognizerAction(
        _ recognizer: UILongPressGestureRecognizer,
        context: Context
    ) {
        let at = recognizer.location(in: nil)
        let coordinator = context.coordinator
        if recognizer.state == .began {
            let local = context.converter.localLocation
            coordinator.origin = CGPoint(x: at.x - local.x, y: at.y - local.y)
        }
        let origin = coordinator.origin
        touched(recognizer.state, CGPoint(x: at.x - origin.x, y: at.y - origin.y))
    }

    /// Where the control was in the window as the finger came down.
    final class Coordinator {
        var origin = CGPoint.zero
    }
}
