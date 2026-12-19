import SwiftUI

/// Draws the words of an agent's markdown, `em` big (`MarkdownWords`). Code inline stands in a
/// box as GitHub's Primer draws it: on its wash, rounded, a hairline round it, as far over and
/// under its words as Primer pads them, its words set into it by the room its last letter leaves
/// after them (`MarkdownBlockView.styled`), so it has that room on both sides and never covers the
/// words around it; code running over more than one line has a box on each, open at the break.
/// While an answer is revealed, its words that came lately fade in over `Metrics.Chat.fadeIn`
/// from when each shows (`FadeIn`), clear until then, at the display's clock `now`, drawn again as
/// `now` moves and never laid out again for it. A line with neither is drawn as it's laid out.
struct MarkdownRenderer: TextRenderer {
    let em: CGFloat
    /// The colours code's box is drawn in.
    let palette: Palette
    var now: CFTimeInterval?

    var displayPadding: EdgeInsets {
        EdgeInsets(top: lift, leading: 0, bottom: lift, trailing: room)
    }

    func draw(layout: Text.Layout, in context: inout GraphicsContext) {
        for line in layout {
            if line.contains(where: { $0[InlineCode.self] != nil || $0[FadeIn.self] != nil }) {
                draw(line, in: context)
            } else {
                context.draw(line)
            }
        }
    }

    /// How far a box of code reaches past its words on each side, and over and under them.
    private var room: CGFloat { em * Primer.codeRoom }
    private var lift: CGFloat { em * Primer.codeLift }

    /// `line`'s boxes of code under its words, then its words, each as far faded in as it is.
    private func draw(_ line: Text.Layout.Line, in context: GraphicsContext) {
        var box: CGRect?
        var shade = 1.0
        for run in line {
            guard let code = run[InlineCode.self] else {
                if let open = box { draw(open, ends: false, opacity: shade, in: context) }
                box = nil
                continue
            }
            let bounds = run.typographicBounds.rect
            if box == nil { shade = opacity(of: run) }
            box = box.map { $0.union(bounds) } ?? bounds
            if code.ends, let shut = box {
                draw(shut, ends: true, opacity: shade, in: context)
                box = nil
            }
        }
        if let open = box { draw(open, ends: false, opacity: shade, in: context) }
        for run in line {
            var drawn = context
            drawn.opacity = opacity(of: run)
            if run[InlineCode.self] != nil { drawn.translateBy(x: room, y: 0) }
            drawn.draw(run)
        }
    }

    /// The box of code whose words stand in `words`, which `ends` it or runs on to the next line,
    /// `opacity` of the way in.
    private func draw(_ words: CGRect, ends: Bool, opacity: Double, in context: GraphicsContext) {
        var drawn = context
        drawn.opacity = opacity
        let box = Path(
            roundedRect: CGRect(
                x: words.minX,
                y: words.minY - lift,
                width: words.width + (ends ? 0 : room),
                height: words.height + 2 * lift
            ),
            cornerRadius: em * Primer.codeCorners,
            style: .continuous
        )
        drawn.fill(box, with: .color(palette.bubble))
        drawn.stroke(box, with: .color(palette.washLine), lineWidth: Primer.codeLine)
    }

    /// How far `run` has faded in at `now`: whole unless it came lately, clear before it shows.
    private func opacity(of run: Text.Layout.Run) -> Double {
        guard let now, let fade = run[FadeIn.self] else { return 1 }
        return ((now - fade.at) / Metrics.Chat.fadeIn).clamped(to: 0...1)
    }
}
