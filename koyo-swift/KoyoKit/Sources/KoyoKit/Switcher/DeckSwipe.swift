import SwiftUI
import UIKit

/// A single-finger drag across the deck (`SpaceLevels`), backed by `UIPanGestureRecognizer`
/// limited to one touch so a two-finger pinch out of the deck never drags the cards sideways, and
/// cancelling underlying card touches once the drag begins so a swipe started on a card never
/// opens it on lift.
struct DeckSwipe: UIGestureRecognizerRepresentable {
    let enabled: Bool
    let changed: (CGFloat) -> Void
    let ended: (CGFloat) -> Void

    func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator {
        Coordinator()
    }

    func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
        let pan = UIPanGestureRecognizer()
        pan.maximumNumberOfTouches = 1
        pan.isEnabled = enabled
        pan.delegate = context.coordinator
        return pan
    }

    func updateUIGestureRecognizer(_ pan: UIPanGestureRecognizer, context: Context) {
        pan.isEnabled = enabled
    }

    func handleUIGestureRecognizerAction(_ pan: UIPanGestureRecognizer, context: Context) {
        switch pan.state {
        case .began, .changed:
            changed(pan.translation(in: pan.view).x)
        case .ended, .cancelled:
            ended(pan.velocity(in: pan.view).x)
        case .possible, .failed:
            break
        @unknown default:
            break
        }
    }

    /// Requires a single finger to begin so two fingers pinching on the deck go straight to
    /// `SpacePinch`.
    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
            gestureRecognizer.numberOfTouches == 1
        }
    }
}
