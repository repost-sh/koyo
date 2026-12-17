import SwiftUI
import UIKit

/// Captured snapshot of an outgoing full-screen session view, keeping `UIKit` out of `Space`.
@MainActor
struct SpaceSnapshot {
    let view: UIView
}

/// Horizontal GPU slide transform applied to `SpaceLevels` while a newly spawned up-close session
/// enters from the right, reading `motion.slide` only while a slide is active so idle frames and
/// pinches pay zero cost.
struct SpaceSlide: ViewModifier {
    let motion: SpaceMotion
    let active: Bool

    func body(content: Content) -> some View {
        let offset = active ? motion.slide : 0
        content.modifier(SlideEffect(offset: offset))
    }
}

/// GPU translation effect moving a full-screen session view horizontally by `offset * size.width`.
struct SlideEffect: GeometryEffect {
    var offset: CGFloat

    nonisolated var animatableData: CGFloat {
        get { offset }
        set { offset = newValue }
    }

    func effectValue(size: CGSize) -> ProjectionTransform {
        ProjectionTransform(CGAffineTransform(translationX: offset * size.width, y: 0))
    }
}

/// The outgoing session's snapshot sliding off-screen to the left (`0 -> -width`) as the newly
/// spawned session slides in from the right (`+width -> 0`).
struct OutgoingSlide: View {
    let snapshot: SpaceSnapshot
    let motion: SpaceMotion

    var body: some View {
        SnapshotHost(snapshot: snapshot.view)
            .modifier(SlideEffect(offset: motion.slide - 1))
    }
}

/// Runs a deferred one-frame zoom or slide transition in an isolated background leaf so clearing
/// `space.pendingTransition` on frame 1 of the animation never invalidates `TabSpace.body`.
struct SpaceTransitionDriver: View {
    let space: Space

    var body: some View {
        Color.clear
            .task(id: space.pendingTransition) {
                guard let transition = space.pendingTransition else { return }
                await Task.yield()
                space.startPending(transition)
            }
    }
}

/// Hosts a captured UIKit snapshot view sized to its SwiftUI container.
private struct SnapshotHost: UIViewRepresentable {
    let snapshot: UIView

    func makeUIView(context: Context) -> UIView {
        let container = UIView()
        container.backgroundColor = .clear
        container.isUserInteractionEnabled = false
        attach(snapshot, to: container)
        return container
    }

    func updateUIView(_ container: UIView, context: Context) {
        if snapshot.superview !== container {
            for child in container.subviews { child.removeFromSuperview() }
            attach(snapshot, to: container)
        }
    }

    private func attach(_ view: UIView, to container: UIView) {
        view.frame = container.bounds
        view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        container.addSubview(view)
    }
}
