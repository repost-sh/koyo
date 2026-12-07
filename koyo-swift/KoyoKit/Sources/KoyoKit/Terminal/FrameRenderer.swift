import CoreText
import UIKit

/// Draws a terminal's frame with Core Text: each run's background as one rectangle, each cell's
/// text from a cache of laid-out glyphs, its underline, strikethrough and overline, the
/// selection, and the cursor. Box-drawing characters are drawn by the font, as text, so they
/// meet only as well as its glyphs fill a cell.
@MainActor
final class FrameRenderer {
    private struct Style: Hashable {
        let text: String
        let bold: Bool
        let italic: Bool
        let color: RGB
    }

    /// Fonts by bold and italic.
    private var fonts: [Int: CTFont] = [:]
    private var glyphs: [Style: CTLine] = [:]
    /// The most laid-out cells kept; past it the cache starts again.
    private let cacheLimit = 4096

    var font: UIFont {
        didSet {
            fonts = [:]
            glyphs = [:]
        }
    }

    init(font: UIFont) {
        self.font = font
    }

    func draw(_ frame: TerminalFrame, metrics: CellMetrics, in context: CGContext, selection: UIColor) {
        context.setFillColor(frame.background.cgColor)
        context.fill(CGRect(x: 0, y: 0, width: CGFloat(frame.cols) * metrics.width, height: CGFloat(frame.rows) * metrics.height))
        context.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        for (index, row) in frame.lines.enumerated() {
            let top = CGFloat(index) * metrics.height
            for run in row.runs {
                draw(run, top: top, frame: frame, metrics: metrics, in: context, selection: selection)
            }
        }
        if let cursor = frame.cursor, cursor.visible {
            drawCursor(cursor, color: frame.cursorColor ?? frame.foreground, metrics: metrics, in: context)
        }
    }

    private func draw(
        _ run: TerminalFrame.Run,
        top: CGFloat,
        frame: TerminalFrame,
        metrics: CellMetrics,
        in context: CGContext,
        selection: UIColor
    ) {
        let inverse = run.attributes.contains(.inverse)
        let foreground = (inverse ? run.background : run.foreground) ?? (inverse ? frame.background : frame.foreground)
        let background = inverse ? (run.foreground ?? frame.foreground) : run.background
        let span = CGRect(
            x: CGFloat(run.first) * metrics.width,
            y: top,
            width: CGFloat(run.cells.count) * metrics.width,
            height: metrics.height
        )
        if let background {
            context.setFillColor(background.cgColor)
            context.fill(span)
        }
        if run.attributes.contains(.selected) {
            context.setFillColor(selection.cgColor)
            context.fill(span)
        }
        let alpha: CGFloat = run.attributes.contains(.faint) ? 0.5 : 1
        if !run.attributes.contains(.invisible) {
            let baseline = top + metrics.ascent
            for (offset, cell) in run.cells.enumerated() where !cell.text.isEmpty {
                let x = CGFloat(run.first + offset) * metrics.width
                context.saveGState()
                context.setAlpha(alpha)
                context.textPosition = CGPoint(x: x, y: baseline)
                CTLineDraw(line(for: cell.text, attributes: run.attributes, color: foreground), context)
                context.restoreGState()
            }
        }
        drawLines(run, span: span, color: run.underlineColor ?? foreground, metrics: metrics, in: context)
    }

    /// The run's underline in its style, and its strikethrough and overline.
    private func drawLines(_ run: TerminalFrame.Run, span: CGRect, color: RGB, metrics: CellMetrics, in context: CGContext) {
        let thickness = max(1, metrics.height / 16)
        let under = span.minY + metrics.ascent + thickness * 1.5
        context.saveGState()
        context.setStrokeColor(color.cgColor)
        context.setLineWidth(thickness)
        switch run.underline {
        case .none:
            break
        case .single:
            stroke(from: span.minX, to: span.maxX, at: under, in: context)
        case .double:
            stroke(from: span.minX, to: span.maxX, at: under - thickness, in: context)
            stroke(from: span.minX, to: span.maxX, at: under + thickness, in: context)
        case .curly:
            let wave = CGMutablePath()
            wave.move(to: CGPoint(x: span.minX, y: under))
            var x = span.minX
            let step = metrics.width / 2
            var up = true
            while x < span.maxX {
                wave.addQuadCurve(
                    to: CGPoint(x: x + step, y: under),
                    control: CGPoint(x: x + step / 2, y: under + (up ? -thickness * 2 : thickness * 2))
                )
                x += step
                up.toggle()
            }
            context.addPath(wave)
            context.strokePath()
        case .dotted:
            context.setLineDash(phase: 0, lengths: [thickness, thickness * 2])
            stroke(from: span.minX, to: span.maxX, at: under, in: context)
        case .dashed:
            context.setLineDash(phase: 0, lengths: [thickness * 4, thickness * 2])
            stroke(from: span.minX, to: span.maxX, at: under, in: context)
        }
        context.setLineDash(phase: 0, lengths: [])
        if run.attributes.contains(.strikethrough) {
            stroke(from: span.minX, to: span.maxX, at: span.minY + metrics.height / 2, in: context)
        }
        if run.attributes.contains(.overline) {
            stroke(from: span.minX, to: span.maxX, at: span.minY + thickness / 2, in: context)
        }
        context.restoreGState()
    }

    private func stroke(from start: CGFloat, to end: CGFloat, at y: CGFloat, in context: CGContext) {
        context.move(to: CGPoint(x: start, y: y))
        context.addLine(to: CGPoint(x: end, y: y))
        context.strokePath()
    }

    private func drawCursor(_ cursor: TerminalFrame.Cursor, color: RGB, metrics: CellMetrics, in context: CGContext) {
        let cell = CGRect(
            x: CGFloat(cursor.col) * metrics.width,
            y: CGFloat(cursor.row) * metrics.height,
            width: metrics.width,
            height: metrics.height
        )
        let thickness = max(1, metrics.width / 6)
        context.saveGState()
        switch cursor.shape {
        case .block:
            context.setFillColor(color.cgColor.copy(alpha: 0.6) ?? color.cgColor)
            context.fill(cell)
        case .bar:
            context.setFillColor(color.cgColor)
            context.fill(CGRect(x: cell.minX, y: cell.minY, width: thickness, height: cell.height))
        case .underline:
            context.setFillColor(color.cgColor)
            context.fill(CGRect(x: cell.minX, y: cell.maxY - thickness, width: cell.width, height: thickness))
        case .hollowBlock:
            context.setStrokeColor(color.cgColor)
            context.setLineWidth(thickness / 2)
            context.stroke(cell.insetBy(dx: thickness / 4, dy: thickness / 4))
        }
        context.restoreGState()
    }

    /// `text` laid out in the font its attributes choose and `color`, from the cache.
    private func line(for text: String, attributes: TerminalFrame.Attributes, color: RGB) -> CTLine {
        let style = Style(
            text: text,
            bold: attributes.contains(.bold),
            italic: attributes.contains(.italic),
            color: color
        )
        if let line = glyphs[style] { return line }
        if glyphs.count >= cacheLimit { glyphs = [:] }
        let attributed = NSAttributedString(string: text, attributes: [
            .font: font(bold: style.bold, italic: style.italic),
            .foregroundColor: color.cgColor,
        ])
        let line = CTLineCreateWithAttributedString(attributed)
        glyphs[style] = line
        return line
    }

    private func font(bold: Bool, italic: Bool) -> CTFont {
        let index = (bold ? 1 : 0) | (italic ? 2 : 0)
        if let font = fonts[index] { return font }
        var traits: CTFontSymbolicTraits = []
        if bold { traits.insert(.traitBold) }
        if italic { traits.insert(.traitItalic) }
        let base = font as CTFont
        let styled = CTFontCreateCopyWithSymbolicTraits(base, 0, nil, traits, traits) ?? base
        fonts[index] = styled
        return styled
    }
}

extension RGB {
    var cgColor: CGColor {
        CGColor(srgbRed: CGFloat(red) / 255, green: CGFloat(green) / 255, blue: CGFloat(blue) / 255, alpha: 1)
    }
}
