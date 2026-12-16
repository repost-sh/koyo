import SwiftUI
import UIKit

/// A two-finger pinch over the zoom space, backed by `UIPinchGestureRecognizer` so single-finger
/// gestures beneath it (swiping the deck, scrolling a page, tapping a card) recognize immediately
/// without waiting for a pinch to fail, while a real two-finger pinch begins on the first pixel of
/// scale change and cancels underlying touches so lifting never opens a card.
struct SpacePinch: UIGestureRecognizerRepresentable {
    /// How far the scale must move from 1 before the pinch picks a direction and starts moving the
    /// space: tiny enough to feel immediate, wide enough to ignore touch-down jitter.
    private static let threshold: CGFloat = 0.005

    let enabled: Bool
    let began: (CGPoint, CGFloat) -> Void
    let changed: (CGFloat) -> Void
    let ended: (CGFloat, CGFloat) -> Void
    let cancelled: () -> Void

    func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator {
        Coordinator()
    }

    func makeUIGestureRecognizer(context: Context) -> UIPinchGestureRecognizer {
        let recognizer = UIPinchGestureRecognizer()
        recognizer.isEnabled = enabled
        recognizer.delegate = context.coordinator
        return recognizer
    }

    func updateUIGestureRecognizer(_ recognizer: UIPinchGestureRecognizer, context: Context) {
        recognizer.isEnabled = enabled
    }

    func handleUIGestureRecognizerAction(
        _ recognizer: UIPinchGestureRecognizer,
        context: Context
    ) {
        let coordinator = context.coordinator
        switch recognizer.state {
        case .began:
            coordinator.started = false
            coordinator.startLocation = context.converter.location(in: .global)
            fallthrough
        case .changed:
            if !coordinator.started {
                guard abs(recognizer.scale - 1) >= Self.threshold else { return }
                coordinator.started = true
                began(coordinator.startLocation, recognizer.scale)
            }
            changed(recognizer.scale)
        case .ended:
            if coordinator.started {
                coordinator.started = false
                ended(recognizer.scale, recognizer.velocity)
            }
        case .cancelled, .failed:
            if coordinator.started {
                coordinator.started = false
                cancelled()
            }
        case .possible:
            break
        @unknown default:
            break
        }
    }

    /// Lets the pinch recognize alongside scroll views so two fingers over the overview grid or a
    /// session timeline start zooming even when they drift slightly.
    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        var started = false
        var startLocation = CGPoint.zero

        func gestureRecognizer(
            _ gestureRecognizer: UIGestureRecognizer,
            shouldRecognizeSimultaneouslyWith otherGestureRecognizer: UIGestureRecognizer
        ) -> Bool {
            otherGestureRecognizer.view is UIScrollView
        }
    }
}
