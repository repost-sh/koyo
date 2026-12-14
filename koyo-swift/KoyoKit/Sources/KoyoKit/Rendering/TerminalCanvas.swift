import KoyoPhone
import KoyoWire
import Metal
import QuartzCore
import SwiftUI
import UIKit

extension EnvironmentValues {
    /// How much smaller than its own size a container draws a terminal's view, as a pinch's scale
    /// or a card's does, set beside the `scaleEffect` that draws it so: 1 at its own size. The
    /// view keeps its bounds and its grid, and draws its glyphs for that scale from its atlas's
    /// smaller levels, so text stays sharp and steady at every scale the pinch passes through.
    @Entry var terminalZoom: CGFloat = 1
}

/// A view a terminal's frame is drawn in, on the GPU (`FrameRenderer`), only when something
/// changed (a new frame, a new size, a new zoom), at once when it hadn't drawn for a refresh and
/// otherwise at the display's next, up to 120 times a second.
/// It clips to its bounds at every scale. `fit` says how a grid sits in it: its own grid as it is
/// and one another device leads fitted to its width in a font sized for that, or any grid scaled
/// so its width fills the view's, the rule every card of the overview follows. Its zoom is the
/// scale a container draws it at (`terminalZoom`).
@MainActor
class TerminalCanvas: UIView {
    enum Fit {
        /// The grid this phone leads as it is; one another device leads in the font size that
        /// fits its columns in the view's width.
        case own
        /// Any grid scaled so its width fills the view's.
        case width
    }

    override class var layerClass: AnyClass { CAMetalLayer.self }

    /// The scale a container draws the view at, 1 at its own size.
    var zoom: CGFloat = 1 {
        didSet {
            guard zoom != oldValue else { return }
            redraw()
        }
    }

    /// The font size the grid is drawn in, after Dynamic Type.
    private(set) var pointSize: CGFloat
    private let fit: Fit
    private var shown: TerminalFrame?
    private var renderer: FrameRenderer?
    private var link: CADisplayLink?
    private var pending = false
    /// When it last drew, so a change a refresh or more after it draws at once.
    private var drewAt: CFTimeInterval = 0
    /// The font size a grid led elsewhere was last fitted at, for its columns and the width.
    private var fitted: Fitted?

    /// The font size a grid led elsewhere was fitted at, and what it was fitted for.
    private struct Fitted {
        let cols: Int
        let width: CGFloat
        let pointSize: CGFloat
        let size: CGFloat
    }

    private var metalLayer: CAMetalLayer { unsafeDowncast(layer, to: CAMetalLayer.self) }

    init(pointSize: CGFloat, fit: Fit) {
        self.pointSize = pointSize
        self.fit = fit
        super.init(frame: .zero)
        isOpaque = true
        clipsToBounds = true
        metalLayer.device = TerminalGPU.shared?.device
        metalLayer.pixelFormat = TerminalGPU.format
        metalLayer.framebufferOnly = true
        metalLayer.isOpaque = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    /// The font size `pointSize`, a size Settings gives, comes to once Dynamic Type scales it, as
    /// every terminal's view draws it.
    static func scaled(_ pointSize: CGFloat) -> CGFloat {
        UIFontMetrics(forTextStyle: .body).scaledValue(for: pointSize)
    }

    /// The cell the grid was last drawn in, at its own size; nil until a frame was drawn.
    var cell: CellMetrics? { renderer?.atlas.metrics }

    /// Draws `frame` at the next display refresh.
    func show(_ frame: TerminalFrame?) {
        shown = frame
        redraw()
    }

    /// Draws in a font `pointSize` from now on.
    func resize(pointSize: CGFloat) {
        guard pointSize != self.pointSize else { return }
        self.pointSize = pointSize
        redraw()
    }

    /// Draws again: at once when it last drew a refresh or more ago, as a keystroke's echo
    /// after a pause does; else at the next refresh, so changes coming faster draw once each.
    func redraw() {
        pending = true
        guard window != nil else { return }
        if CACurrentMediaTime() - drewAt >= 1.0 / 120 {
            step()
            return
        }
        if link == nil {
            let link = CADisplayLink(
                target: LinkTarget { [weak self] in self?.step() },
                selector: #selector(LinkTarget.step)
            )
            link.preferredFrameRateRange = CAFrameRateRange(
                minimum: 60,
                maximum: 120,
                preferred: 120
            )
            link.add(to: .main, forMode: .common)
            self.link = link
        }
        link?.isPaused = false
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        redraw()
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil {
            link?.invalidate()
            link = nil
        } else {
            redraw()
        }
    }

    private func step() {
        guard pending else {
            link?.isPaused = true
            return
        }
        pending = false
        drewAt = CACurrentMediaTime()
        draw()
    }

    private func draw() {
        guard let gpu = TerminalGPU.shared, bounds.width > 0, bounds.height > 0 else { return }
        let screen = traitCollection.displayScale
        let drawable = CGSize(
            width: max(1, (bounds.width * screen * zoom).rounded()),
            height: max(1, (bounds.height * screen * zoom).rounded())
        )
        if metalLayer.drawableSize != drawable { metalLayer.drawableSize = drawable }
        guard let frame = shown else { return clear(gpu) }
        let size = fontSize(for: frame)
        guard let atlas = GlyphAtlas.of(pointSize: size, scale: screen, device: gpu.device) else {
            return
        }
        let renderer = renderer ?? FrameRenderer(atlas: atlas, gpu: gpu)
        renderer.use(atlas)
        self.renderer = renderer
        let grid = renderer.extent(of: frame)
        let scale =
            switch fit {
            case .own: zoom
            case .width: zoom * bounds.width * screen / max(1, grid.width)
            }
        guard let target = metalLayer.nextDrawable(), let buffer = gpu.queue.makeCommandBuffer()
        else { return }
        let drawing = TerminalSignposts.drawing()
        renderer.encode(
            frame,
            into: target.texture,
            on: buffer,
            scale: scale,
            selection: selection
        )
        TerminalSignposts.drawn(drawing)
        let (terminal, sequence) = (frame.terminal, frame.sequence)
        buffer.addCompletedHandler { done in
            TerminalSignposts.gpu(terminal, sequence, (done.gpuEndTime - done.gpuStartTime) * 1000)
            TerminalSignposts.shown(terminal, sequence)
        }
        buffer.present(target)
        buffer.commit()
    }

    /// The view before its terminal's first screen, on the terminal's own ground.
    private func clear(_ gpu: TerminalGPU) {
        guard let target = metalLayer.nextDrawable(), let buffer = gpu.queue.makeCommandBuffer()
        else { return }
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = target.texture
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].storeAction = .store
        pass.colorAttachments[0].clearColor = RGB.terminalGround.clear
        buffer.makeRenderCommandEncoder(descriptor: pass)?.endEncoding()
        buffer.present(target)
        buffer.commit()
    }

    /// The font size `frame`'s grid is drawn in: the view's own, or for a grid another device
    /// leads drawn as the view's own, the size whose cells fit its columns in the view's width
    /// (`CellMetrics.pointSize(fitting:in:from:scale:)`), kept while they and the width stay.
    private func fontSize(for frame: TerminalFrame) -> CGFloat {
        guard fit == .own, frame.flags.contains(.leadsElsewhere), frame.cols > 0 else {
            return pointSize
        }
        if let fitted, fitted.cols == frame.cols, fitted.width == bounds.width,
            fitted.pointSize == pointSize
        {
            return fitted.size
        }
        let size = CellMetrics.pointSize(
            fitting: frame.cols,
            in: bounds.width,
            from: pointSize,
            scale: traitCollection.displayScale
        )
        fitted = Fitted(cols: frame.cols, width: bounds.width, pointSize: pointSize, size: size)
        return size
    }

    /// The selection's colour: the tint, at a third.
    private var selection: SIMD4<UInt8> {
        var red: CGFloat = 0
        var green: CGFloat = 0
        var blue: CGFloat = 0
        var alpha: CGFloat = 0
        tintColor.resolvedColor(with: traitCollection).getRed(
            &red,
            green: &green,
            blue: &blue,
            alpha: &alpha
        )
        let byte = { (value: CGFloat) in UInt8((value.clamped(to: 0...1) * 255).rounded()) }
        return SIMD4(byte(red), byte(green), byte(blue), byte(0.35))
    }
}

/// What a display link calls, on the main thread: `step`, which holds what it steps weakly, so the
/// link doesn't keep it alive.
@MainActor
final class LinkTarget: NSObject {
    private let stepping: () -> Void

    init(_ step: @escaping () -> Void) {
        stepping = step
    }

    @objc func step() {
        stepping()
    }
}
