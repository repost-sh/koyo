import SwiftUI

/// A finger pulling down, while it `allows` one: how far it has gone and how fast it goes, from as
/// it starts until it lifts. One that starts any other way is left to what scrolls under it, which
/// waits to know.
struct PullDownGesture: UIGestureRecognizerRepresentable {
    let allows: Bool
    let pulled: (UIGestureRecognizer.State, _ by: CGSize, _ speed: CGFloat) -> Void

    func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

    func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
        let pan = UIPanGestureRecognizer()
        pan.maximumNumberOfTouches = 1
        pan.delegate = context.coordinator
        context.coordinator.allows = allows
        return pan
    }

    func updateUIGestureRecognizer(_ pan: UIPanGestureRecognizer, context: Context) {
        context.coordinator.allows = allows
    }

    func handleUIGestureRecognizerAction(_ pan: UIPanGestureRecognizer, context: Context) {
        let by = pan.translation(in: nil)
        pulled(pan.state, CGSize(width: by.x, height: by.y), pan.velocity(in: nil).y)
    }

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        var allows = true

        func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
            guard allows, let pan = recognizer as? UIPanGestureRecognizer else { return false }
            let speed = pan.velocity(in: nil)
            return speed.y > abs(speed.x)
        }

        func gestureRecognizer(
            _ recognizer: UIGestureRecognizer,
            shouldBeRequiredToFailBy other: UIGestureRecognizer
        ) -> Bool {
            other is UIPanGestureRecognizer && other.view is UIScrollView
        }
    }
}
