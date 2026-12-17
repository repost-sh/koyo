import KoyoPhone
import KoyoWire
import Metal
import QuartzCore
import SwiftUI
import UIKit

extension EnvironmentValues {
    /// How much smaller than its own size a container draws a terminal's view, as a pinch's scale
    /// or a card's does, set beside the `scaleEffect` that draws it so: 1 at its own size. The
    /// view keeps its bounds and its grid, and once the scale settles draws its glyphs for it from
    /// its atlas's smaller levels, so text stays sharp and steady at the scale it comes to.
    @Entry var terminalZoom: CGFloat = 1
}

/// A view a terminal's frame is drawn in, on the GPU (`FrameRenderer`), only when something
/// changed: a new frame at once, since the core's VT thread paces a terminal's frames to the
/// display's refresh, the one gate they pass, so a keystroke's echo draws as soon as it comes;
/// a new size, a new font or a zoom that settled once for all of them, at the display's next
/// update. A zoom changing, as a pinch or an animation passes through scales, changes neither its
/// drawable nor its drawing, which the container's scale shows scaled: once no animation of it
/// runs and it held still a moment (`zoomSettles`), the view draws again, its drawable sized for
/// it.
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

    /// The scale a container draws the view at, 1 at its own size, as it was last told.
    private(set) var zoom: CGFloat = 1

    /// How long the zoom holds still, no animation of it running, before it has settled: longer
    /// than a pinch's fingers take between two moves.
    static let zoomSettles = Duration.milliseconds(150)

    /// The font size the grid is drawn in, after Dynamic Type.
    private(set) var pointSize: CGFloat
    private let fit: Fit
    private var shown: TerminalFrame?
    private var renderer: FrameRenderer?
    /// The zoom its drawable is sized and its frames are drawn for: the zoom as it last settled.
    private var drawnZoom: CGFloat = 1
    /// How many animations of the zoom its container runs now (`beginZoomAnimation`).
    private var zoomAnimations = 0
    /// Delayed settle scheduled after an animated zoom ends.
    private var settleTask: Task<Void, Never>?
    /// The font size a grid led elsewhere was last fitted at, for its columns and the width.
    private var fitted: Fitted?
    /// Whether this canvas currently intersects the visible viewport of its pager.
    private var visible = true
    /// Whether a frame or layout update arrived while offscreen or while no drawable was ready.
    private var needsDraw = false
    /// Whether at least one real terminal frame has been presented to the Metal layer.
    private var hasDrawnFrame = false
    /// Last background colour written to `metalLayer.backgroundColor`.
    private var drawnBackground: RGB = .terminalGround
    /// Snapshot of the inputs last presented so redundant `display(_:)` passes skip drawing twice.
    private var drawnState: DrawnState?

    private struct DrawnState: Equatable {
        let frameID: UInt64?
        let bounds: CGSize
        let screen: CGFloat
        let zoom: CGFloat
        let pointSize: CGFloat
        let selection: SIMD4<UInt8>
    }

    /// The font size a grid led elsewhere was fitted at, and what it was fitted for.
    private struct Fitted {
        let cols: Int
        let width: CGFloat
        let pointSize: CGFloat
        let size: CGFloat
    }

    private var metalLayer: CAMetalLayer { unsafeDowncast(layer, to: CAMetalLayer.self) }

    init(pointSize: CGFloat, fit: Fit, zoom: CGFloat = 1) {
        self.pointSize = pointSize
        self.fit = fit
        self.zoom = zoom
        self.drawnZoom = zoom
        super.init(frame: .zero)
        isOpaque = true
        clipsToBounds = true
        metalLayer.device = TerminalGPU.shared?.device
        metalLayer.pixelFormat = TerminalGPU.format
        metalLayer.framebufferOnly = true
        metalLayer.allowsNextDrawableTimeout = false
        metalLayer.isOpaque = true
        metalLayer.contentsGravity = .topLeft
        metalLayer.backgroundColor = RGB.terminalGround.cgColor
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

    /// Draws `frame` at once, unless it's the one it shows; off the screen, defers until visible
    /// so offscreen Metal layers never exhaust their drawable pool or stall the main thread.
    func show(_ frame: TerminalFrame?) {
        guard frame != shown else { return }
        shown = frame
        if window != nil { draw() }
    }

    /// Updates whether this canvas is currently visible in its container; becoming visible flushes
    /// any frame that arrived while offscreen immediately so swiping never flashes stale content.
    func setVisible(_ now: Bool) {
        guard now != visible else { return }
        visible = now
        if now, window != nil, needsDraw || !hasDrawnFrame {
            draw()
        }
    }

    /// Sets the zoom scale immediately when no zoom animation is running.
    func setZoom(_ target: CGFloat) {
        guard target != zoom else { return }
        zoom = target
        settleTask?.cancel()
        settleTask = nil
        if zoomAnimations == 0 { settle() }
    }

    /// Records an animated zoom to `target`, deferring drawable resizing until every overlapping
    /// animation completes and the zoom rests for `zoomSettles`. Returns an idempotent completion
    /// handler to invoke when the animation finishes.
    func beginZoomAnimation(to target: CGFloat) -> @MainActor () -> Void {
        zoom = target
        settleTask?.cancel()
        settleTask = nil
        zoomAnimations += 1
        var finished = false
        return { [weak self] in
            guard !finished else { return }
            finished = true
            self?.endZoomAnimation()
        }
    }

    private func endZoomAnimation() {
        zoomAnimations = max(0, zoomAnimations - 1)
        guard zoomAnimations == 0, zoom != drawnZoom else { return }
        guard window != nil else { return settle() }
        settleTask?.cancel()
        settleTask = Task { [weak self] in
            try? await Task.sleep(for: Self.zoomSettles)
            guard !Task.isCancelled, let self, self.zoomAnimations == 0 else { return }
            self.settleTask = nil
            self.settle()
        }
    }

    /// Draws in a font `pointSize` from now on.
    func resize(pointSize: CGFloat) {
        guard pointSize != self.pointSize else { return }
        self.pointSize = pointSize
        redraw()
    }

    /// Draws again at the display's next update, once for every change before it.
    func redraw() {
        layer.setNeedsDisplay()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        redraw()
    }

    /// Off the screen, a zoom has nothing to settle from: it's drawn for at once, when it shows
    /// again.
    override func didMoveToWindow() {
        super.didMoveToWindow()
        settleTask?.cancel()
        settleTask = nil
        settle()
        if window != nil {
            drawnState = nil
            redraw()
        }
    }

    /// What the layer asks at the update it was marked for: the drawing.
    override func display(_ layer: CALayer) {
        draw()
    }

    /// Draws for the zoom as it is now, if it isn't what it's drawn for.
    private func settle() {
        guard zoom != drawnZoom else { return }
        drawnZoom = zoom
        redraw()
    }

    private func draw() {
        guard let gpu = TerminalGPU.shared, bounds.width > 0, bounds.height > 0 else { return }
        if !visible, hasDrawnFrame {
            needsDraw = true
            return
        }
        let screen = traitCollection.displayScale
        let selectionColor = selection
        let state = DrawnState(
            frameID: shown?.id,
            bounds: bounds.size,
            screen: screen,
            zoom: drawnZoom,
            pointSize: pointSize,
            selection: selectionColor
        )
        if !needsDraw, state == drawnState { return }
        let contentsScale = max(0.01, screen * drawnZoom)
        let drawable = CGSize(
            width: max(1, (bounds.width * contentsScale).rounded()),
            height: max(1, (bounds.height * contentsScale).rounded())
        )
        let background = shown?.background ?? .terminalGround
        syncLayer(contentsScale: contentsScale, drawable: drawable, background: background)
        guard let frame = shown else { return clear(gpu, state: state) }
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
            case .own: drawnZoom
            case .width: drawnZoom * bounds.width * screen / max(1, grid.width)
            }
        guard let target = metalLayer.nextDrawable(), let buffer = gpu.queue.makeCommandBuffer()
        else {
            needsDraw = true
            if visible { redraw() }
            return
        }
        let drawing = TerminalSignposts.drawing()
        renderer.encode(
            frame,
            into: target.texture,
            on: buffer,
            scale: scale,
            selection: selectionColor
        )
        TerminalSignposts.drawn(drawing)
        let (terminal, sequence) = (frame.terminal, frame.sequence)
        buffer.addCompletedHandler { done in
            TerminalSignposts.gpu(terminal, sequence, (done.gpuEndTime - done.gpuStartTime) * 1000)
            TerminalSignposts.shown(terminal, sequence)
        }
        buffer.present(target)
        buffer.commit()
        needsDraw = false
        hasDrawnFrame = true
        drawnState = state
    }

    /// Updates `metalLayer` geometry and background only when changed, disabling implicit actions.
    private func syncLayer(contentsScale: CGFloat, drawable: CGSize, background: RGB) {
        let scaleChanged = metalLayer.contentsScale != contentsScale
        let sizeChanged = metalLayer.drawableSize != drawable
        let colorChanged = drawnBackground != background
        guard scaleChanged || sizeChanged || colorChanged else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        if scaleChanged { metalLayer.contentsScale = contentsScale }
        if sizeChanged { metalLayer.drawableSize = drawable }
        if colorChanged {
            drawnBackground = background
            metalLayer.backgroundColor = background.cgColor
        }
        CATransaction.commit()
    }

    /// The view before its terminal's first screen, on the terminal's own ground.
    private func clear(_ gpu: TerminalGPU, state: DrawnState) {
        guard let target = metalLayer.nextDrawable(), let buffer = gpu.queue.makeCommandBuffer()
        else {
            needsDraw = true
            if visible { redraw() }
            return
        }
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = target.texture
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].storeAction = .store
        pass.colorAttachments[0].clearColor = RGB.terminalGround.clear
        buffer.makeRenderCommandEncoder(descriptor: pass)?.endEncoding()
        buffer.present(target)
        buffer.commit()
        needsDraw = false
        drawnState = state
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
