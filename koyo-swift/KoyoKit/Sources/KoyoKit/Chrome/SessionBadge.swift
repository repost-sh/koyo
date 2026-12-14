import SwiftUI

/// A session's badge, drawn as Rex draws it (`METRICS.md`): a dark face wider than it's tall, its
/// corners continuous, lit a little at the top, with a hairline just inside its edge; on it a
/// terminal's prompt, `>_`, stroked in green with round ends, or a chat's spark in its agent's
/// colour. A tab of several panes has cards stacked behind it, above it in a header and to its
/// side in a caption. It says nothing aloud; the title beside it does.
struct SessionBadge: View {
    enum Kind: Hashable, Sendable {
        case terminal
        case chat(provider: String)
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
                        .offset(x: stack == .beside ? size.width * 0.18 : 0, y: stack == .above ? -size.height * 0.2 : 0)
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
            .overlay { shape.strokeBorder(Palette.badgeRim, lineWidth: 0.5) }
            .frame(width: size.width, height: size.height)
    }

    private var face: some View {
        shape
            .fill(LinearGradient(colors: [Palette.badgeTop, Palette.badge], startPoint: .top, endPoint: .bottom))
            .overlay { shape.inset(by: 0.5).strokeBorder(Palette.badgeRim, lineWidth: 0.5) }
            .overlay { glyph }
            .frame(width: size.width, height: size.height)
    }

    @ViewBuilder
    private var glyph: some View {
        switch kind {
        case .terminal:
            PromptGlyph()
                .stroke(Palette.prompt, style: StrokeStyle(lineWidth: size.height * 0.085, lineCap: .round, lineJoin: .round))
        case .chat(let provider):
            Image(systemName: "sparkle")
                .font(.system(size: size.height * 0.5, weight: .medium))
                .foregroundStyle(Self.color(of: provider))
        }
    }

    /// The colour of the agent a chat runs, as its maker shows it.
    private static func color(of provider: String) -> Color {
        switch provider {
        case "claude": Color(red: 0.85, green: 0.47, blue: 0.34)
        case "gemini": Color(red: 0.31, green: 0.55, blue: 1)
        case "antigravity": Color(red: 0.62, green: 0.48, blue: 1)
        default: Color.accentColor
        }
    }
}

/// A terminal's prompt, `>_`, as strokes in its box: the chevron from a little left of the middle,
/// the underscore after it along the bottom.
private struct PromptGlyph: Shape {
    func path(in rect: CGRect) -> Path {
        let w = rect.width
        let h = rect.height
        var path = Path()
        path.move(to: CGPoint(x: rect.minX + w * 0.31, y: rect.minY + h * 0.31))
        path.addLine(to: CGPoint(x: rect.minX + w * 0.47, y: rect.minY + h * 0.49))
        path.addLine(to: CGPoint(x: rect.minX + w * 0.31, y: rect.minY + h * 0.67))
        path.move(to: CGPoint(x: rect.minX + w * 0.53, y: rect.minY + h * 0.69))
        path.addLine(to: CGPoint(x: rect.minX + w * 0.71, y: rect.minY + h * 0.69))
        return path
    }
}
