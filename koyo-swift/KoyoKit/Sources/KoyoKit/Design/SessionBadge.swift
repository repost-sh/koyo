import KoyoWire
import SwiftUI

/// A session's badge, drawn as Rex draws it (`METRICS.md`): a dark face wider than it's tall, its
/// corners continuous, lit at the top down to its middle, with a dark edge and a light just
/// inside it, brightest at the top; on it a terminal's prompt, `>_`, stroked in green with round
/// ends, or a chat's spark in its agent's colour. A tab of several panes has cards stacked behind
/// it, above it in a header and to its side in a caption. It says nothing aloud; the title beside
/// it does.
struct SessionBadge: View {
    enum Kind: Hashable, Sendable {
        case terminal
        case chat(provider: Provider)
    }

    /// Where the cards behind a badge of several panes show.
    enum Stack {
        case above, beside
    }

    let kind: Kind
    var size = Metrics.Home.badge
    var stack: Stack?

    private var corners: CGFloat { size.height * 0.32 }

    var body: some View {
        face
            .background(alignment: stack == .beside ? .trailing : .top) {
                if let stack {
                    card
                        .scaleEffect(0.86)
                        .offset(
                            x: stack == .beside ? size.width * 0.18 : 0,
                            y: stack == .above ? -size.height * 0.2 : 0
                        )
                }
            }
            .accessibilityHidden(true)
    }

    private var shape: RoundedRectangle {
        RoundedRectangle(cornerRadius: corners, style: .continuous)
    }

    /// A card stacked behind the face.
    private var card: some View {
        shape
            .fill(Palette.badge)
            .overlay { edged }
            .frame(width: size.width, height: size.height)
    }

    private var face: some View {
        shape
            .fill(
                LinearGradient(
                    stops: [
                        .init(color: Palette.badgeTop, location: 0),
                        .init(color: Palette.badge, location: 0.5),
                    ],
                    startPoint: .top,
                    endPoint: .bottom
                )
            )
            .overlay { edged }
            .overlay { glyph }
            .frame(width: size.width, height: size.height)
    }

    /// The dark edge, and the light just inside it.
    private var edged: some View {
        ZStack {
            shape.strokeBorder(Palette.badgeEdge, lineWidth: 0.7)
            shape.inset(by: 0.7).strokeBorder(
                LinearGradient(
                    stops: [
                        .init(color: Palette.badgeRimTop, location: 0),
                        .init(color: Palette.badgeRim, location: 0.3),
                        .init(color: Palette.badgeRimBottom, location: 1),
                    ],
                    startPoint: .top,
                    endPoint: .bottom
                ),
                lineWidth: 0.5
            )
        }
    }

    @ViewBuilder
    private var glyph: some View {
        switch kind {
        case .terminal:
            PromptGlyph()
                .stroke(
                    Palette.prompt,
                    style: StrokeStyle(
                        lineWidth: size.height * 0.058,
                        lineCap: .round,
                        lineJoin: .round
                    )
                )
        case .chat(let provider):
            Image(systemName: "sparkle")
                .font(.system(size: size.height * 0.5, weight: .medium))
                .foregroundStyle(Self.color(of: provider))
        }
    }

    /// The colour of the agent a chat runs, as its maker shows it.
    private static func color(of provider: Provider) -> Color {
        switch provider {
        case .claude: Color(red: 0.85, green: 0.47, blue: 0.34)
        case .gemini: Color(red: 0.31, green: 0.55, blue: 1)
        case .antigravity: Color(red: 0.62, green: 0.48, blue: 1)
        case .other: Color.accentColor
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
