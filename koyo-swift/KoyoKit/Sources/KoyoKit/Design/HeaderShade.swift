import SwiftUI

extension View {
    /// Blurs and fades what scrolls under a session's header, the top `height` of the page, into
    /// the page's `ground`, as strongly as the header `shows`, from 0 to 1.
    func headerShade(height: CGFloat, ground: Color, shows: CGFloat) -> some View {
        overlay(alignment: .top) {
            if shows > 0, height > 0 {
                HeaderShade(height: height, ground: ground)
                    .opacity(shows)
                    .animation(.easeOut(duration: 0.2), value: shows)
            }
        }
    }
}

/// The soft blur behind a session's header and the fade over it, bounded to the header's own room,
/// so the title stays legible and nothing under the header dims.
private struct HeaderShade: View {
    let height: CGFloat
    let ground: Color

    var body: some View {
        ZStack(alignment: .top) {
            HeaderEdgeBlur(height: height)
                .ignoresSafeArea()
            LinearGradient(
                stops: [
                    .init(color: ground.opacity(0.85), location: 0.0),
                    .init(color: ground.opacity(0.72), location: 0.68),
                    .init(color: ground.opacity(0.42), location: 0.86),
                    .init(color: .clear, location: 1.0),
                ],
                startPoint: .top,
                endPoint: .bottom
            )
            .frame(height: height)
            .ignoresSafeArea(edges: .top)
        }
        .allowsHitTesting(false)
    }
}
