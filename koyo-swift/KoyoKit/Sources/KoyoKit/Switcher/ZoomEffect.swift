import SwiftUI

/// A page of the overview at the zoom: the grid as one transform about the tab's card
/// (`Zoom.transform`), moved frame by frame as `progress` animates, nothing in it laid out again;
/// none while there's no zoom about a tab's card on it, or while the space rests on the tab's
/// page, which then shows as it is.
struct ZoomEffect: GeometryEffect {
    let zoom: Zoom?
    var progress: CGFloat

    nonisolated var animatableData: CGFloat {
        get { progress }
        set { progress = newValue }
    }

    func effectValue(size: CGSize) -> ProjectionTransform {
        ProjectionTransform(zoom?.transform(progress) ?? .identity)
    }
}

/// What draws a page of the overview at the zoom (`ZoomEffect`), reading where the zoom is from
/// `motion` itself, so a frame of a pinch changes the transform and nothing it holds.
struct Zoomed<Content: View>: View {
    let motion: SpaceMotion
    let zoom: Zoom?
    let content: Content

    var body: some View {
        content.modifier(ZoomEffect(zoom: zoom, progress: motion.progress))
    }
}

/// A card's outline: the tab's card on its page at the zoom, `zoom` about it, `progress` of the way
/// out, shows its page through the part of it the zoom shows (`Zoom.window`), its corners rounding,
/// its outline coming in and brightening into the ring as it shrinks, all in the grid's terms under
/// the one transform that scales it, so the lines stand as wide on the screen at every scale;
/// every other card shows its `card` with its corners and a hairline round it, the tab's ringed
/// wherever it's drawn.
struct RingedFrame: ViewModifier, Animatable {
    let zoom: Zoom?
    var progress: CGFloat
    let card: CGSize
    let ringed: Bool

    nonisolated var animatableData: CGFloat {
        get { progress }
        set { progress = newValue }
    }

    func body(content: Content) -> some View {
        let scale = max(zoom?.scale(progress) ?? 1, 0.01)
        let window = zoom?.window(progress) ?? CGRect(origin: .zero, size: card)
        let corners = max(0, zoom == nil ? Metrics.Overview.corners : Zoom.corners(at: progress))
        let ring = ringed ? (zoom == nil ? 1 : Zoom.ring(at: progress)) : 0
        let line = 0.75 + (Metrics.Overview.ring - 0.75) * ring
        let out = ((Metrics.Overview.ringGap + Metrics.Overview.ring) * ring - line / 2) / scale
        let hairline = 1 / scale
        let showsEdges = zoom == nil || progress > 0
        content
            .offset(x: -window.minX, y: -window.minY)
            .frame(
                width: max(0, window.width),
                height: max(0, window.height),
                alignment: .topLeading
            )
            .clipShape(.rect(cornerRadius: corners, style: .continuous))
            .overlay {
                if showsEdges {
                    RoundedRectangle(cornerRadius: corners, style: .continuous)
                        .strokeBorder(Palette.hairline, lineWidth: hairline)
                        .opacity(zoom == nil ? 1 : progress.clamped(to: 0...1))
                }
            }
            .overlay {
                if ringed, showsEdges {
                    RoundedRectangle(cornerRadius: max(0, corners + out), style: .continuous)
                        .stroke(Color.primary.opacity(0.35 + 0.65 * ring), lineWidth: line / scale)
                        .padding(-out)
                }
            }
            .offset(x: window.minX, y: window.minY)
            .frame(width: max(0, card.width), height: max(0, card.height), alignment: .topLeading)
    }
}

/// The tab's card's caption at the zoom, `progress` of the way out (`Zoom.caption`).
struct CaptionFade: ViewModifier, Animatable {
    var progress: CGFloat

    nonisolated var animatableData: CGFloat {
        get { progress }
        set { progress = newValue }
    }

    func body(content: Content) -> some View {
        content.opacity(Zoom.caption(at: progress))
    }
}
