import KoyoWire
import SwiftUI

/// A session's badge, drawn as Rex draws it (`METRICS.md`): a dark face wider than it's tall, its
/// corners continuous, lit at the top down to its middle, with a dark edge and a light just
/// inside it, brightest at the top; on it a terminal's prompt, `>_`, stroked in green with round
/// ends, or a chat's spark in its agent's colour. In a header's pill it's `round`, as the pill's own
/// end is. A tab of several panes has a card `stacked` behind it, above it, or to its side when it's
/// round. It says nothing aloud; the title beside it does.
struct SessionBadge: View {
    @Environment(\.palette) private var palette
    enum Kind: Hashable, Sendable {
        case terminal
        case chat(provider: Provider)
    }

    /// How much of its width a card stacked behind it shows at its side.
    static let beside: CGFloat = 0.18

    let kind: Kind
    var size = Metrics.Home.badge
    var stacked = false
    var round = false

    private var corners: CGFloat { size.height * (round ? 0.5 : 0.32) }

    /// The face this badge draws. SpaceXSI's chat badge is as wide as its mark needs.
    static func drawnSize(kind: Kind, size: CGSize) -> CGSize {
        guard case .chat(let provider) = kind else { return size }
        let markHeight = size.height * 0.62
        let markWidth = ProviderMark.slot(provider: provider, height: markHeight).width
        let extra = size.width - markHeight
        return CGSize(width: max(size.width, markWidth + extra), height: size.height)
    }

    private var drawnSize: CGSize { Self.drawnSize(kind: kind, size: size) }

    var body: some View {
        face
            .background(alignment: round ? .trailing : .top) {
                if stacked {
                    card
                        .scaleEffect(0.86)
                        .offset(
                            x: round ? drawnSize.width * Self.beside : 0,
                            y: round ? 0 : -size.height * 0.2
                        )
                }
            }
            .accessibilityHidden(true)
    }

    private var shape: RoundedRectangle {
        RoundedRectangle(cornerRadius: corners, style: .continuous)
    }

    private var isChat: Bool {
        if case .chat = kind { true } else { false }
    }

    /// A card stacked behind the face.
    private var card: some View {
        shape
            .fill(isChat ? Color.white.opacity(0.85) : palette.badge)
            .overlay { edged }
            .frame(width: drawnSize.width, height: drawnSize.height)
    }

    private var face: some View {
        shape
            .fill(
                isChat
                    ? AnyShapeStyle(Color.white)
                    : AnyShapeStyle(
                        LinearGradient(
                            stops: [
                                .init(color: palette.badgeTop, location: 0),
                                .init(color: palette.badge, location: 0.5),
                            ],
                            startPoint: .top,
                            endPoint: .bottom
                        )
                    )
            )
            .overlay { edged }
            .overlay { glyph }
            .frame(width: drawnSize.width, height: drawnSize.height)
    }

    /// The dark edge, and the light just inside it.
    private var edged: some View {
        ZStack {
            shape.strokeBorder(
                isChat ? Color.black.opacity(0.12) : palette.badgeEdge,
                lineWidth: 0.7
            )
            if !isChat {
                shape.inset(by: 0.7).strokeBorder(
                    LinearGradient(
                        stops: [
                            .init(color: palette.badgeRimTop, location: 0),
                            .init(color: palette.badgeRim, location: 0.3),
                            .init(color: palette.badgeRimBottom, location: 1),
                        ],
                        startPoint: .top,
                        endPoint: .bottom
                    ),
                    lineWidth: 0.5
                )
            }
        }
    }

    @ViewBuilder
    private var glyph: some View {
        switch kind {
        case .terminal:
            PromptGlyph()
                .stroke(
                    palette.prompt,
                    style: StrokeStyle(
                        lineWidth: size.height * 0.058,
                        lineCap: .round,
                        lineJoin: .round
                    )
                )
                .frame(height: round ? size.height * 0.76 : nil)
        case .chat(let provider):
            ProviderMark(provider: provider, size: size.height * 0.62, framed: false)
        }
    }
}

/// A terminal's prompt, `>_`, as strokes in its box, where Rex draws it: the chevron from a third
/// of the way in, its point at the middle, the underscore after it along the chevron's foot.
private struct PromptGlyph: Shape {
    func path(in rect: CGRect) -> Path {
        let w = rect.width
        let h = rect.height
        var path = Path()
        path.move(to: CGPoint(x: rect.minX + w * 0.34, y: rect.minY + h * 0.31))
        path.addLine(to: CGPoint(x: rect.minX + w * 0.50, y: rect.minY + h * 0.4925))
        path.addLine(to: CGPoint(x: rect.minX + w * 0.34, y: rect.minY + h * 0.675))
        path.move(to: CGPoint(x: rect.minX + w * 0.55, y: rect.minY + h * 0.675))
        path.addLine(to: CGPoint(x: rect.minX + w * 0.68, y: rect.minY + h * 0.675))
        return path
    }
}
