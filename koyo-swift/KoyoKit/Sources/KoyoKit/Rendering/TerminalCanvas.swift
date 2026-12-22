import KoyoPhone
import KoyoWire
import Metal
import QuartzCore
import UIKit

/// A view a terminal's frame is drawn in, on the GPU (`FrameRenderer`), only when something
/// changed: a new frame at once, since the core's VT thread paces a terminal's frames to the
/// display's refresh, the one gate they pass, so a keystroke's echo draws as soon as it comes;
/// a new size or a new font once for all of them, at the display's next update. It clips to its
/// bounds. Its own grid is drawn as it is, and one another device leads is fitted to its width in
/// a font sized for that. Its cursor shows as the Mac's does (`CursorLook`): in its shape while
/// the terminal has the keys, blinking every 530 ms as a program asks, and hollow without them.
@MainActor
class TerminalCanvas: UIView {
    override class var layerClass: AnyClass { CAMetalLayer.self }

    /// The font size the grid is drawn in, after Dynamic Type.
    private(set) var pointSize: CGFloat
    private var shown: TerminalFrame?
    /// What the frame shown stands on; nil with none.
    private var standing: TerminalGround?
    private var renderer: FrameRenderer?
    /// The font size a grid led elsewhere was last fitted at, for its columns and the width.
    private var fitted: Fitted?
    /// Whether this canvas currently intersects the visible viewport of its pager.
    private var visible = true
    /// Whether a frame or layout update arrived while offscreen or while no drawable was ready.
    private var needsDraw = false
    /// Whether at least one real terminal frame has been presented to the Metal layer.
    private var hasDrawnFrame = false
    /// Last background colour written to `metalLayer.backgroundColor`.
    private var drawnBackground: RGB?
    /// The theme's colours the core draws this terminal in: its ground before a screen says one,
    /// and what selected text stands on; nil before the core gives a theme.
    private var colors: ThemeColors?
    /// Snapshot of the inputs last presented so redundant `display(_:)` passes skip drawing twice.
    private var drawnState: DrawnState?
    /// Whether the terminal has the keys, and whether its cursor's blink is on.
    private var holdsKeys = false
    private var cursorOn = true
    /// Turns the cursor's blink while the terminal has the keys.
    private var blink: Task<Void, Never>?
    /// How long the cursor's blink stays on, and off, as the Mac's does.
    private static let blinking = Duration.milliseconds(530)

    private struct DrawnState: Equatable {
        let frameID: UInt64?
        let standing: TerminalGround?
        let bounds: CGSize
        let screen: CGFloat
        let pointSize: CGFloat
        let selection: SelectionLook
        let cursor: CursorLook
    }

    /// The font size a grid led elsewhere was fitted at, and what it was fitted for.
    private struct Fitted {
        let cols: Int
        let width: CGFloat
        let pointSize: CGFloat
        let size: CGFloat
    }

    private var metalLayer: CAMetalLayer { unsafeDowncast(layer, to: CAMetalLayer.self) }

    init(pointSize: CGFloat) {
        self.pointSize = pointSize
        super.init(frame: .zero)
        isOpaque = true
        clipsToBounds = true
        metalLayer.device = TerminalGPU.shared?.device
        metalLayer.pixelFormat = TerminalGPU.format
        metalLayer.framebufferOnly = true
        metalLayer.allowsNextDrawableTimeout = false
        metalLayer.isOpaque = true
        metalLayer.contentsGravity = .topLeft
    }

    /// Draws the terminal in `colors`, its Mac's theme for the phone's appearance, from now on.
    func paint(_ colors: ThemeColors?) {
        guard colors != self.colors else { return }
        self.colors = colors
        needsDraw = true
        if visible { redraw() }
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

    /// Draws `frame`, which stands on `standing`, at once, unless it's what it shows; off the
    /// screen, defers until visible so offscreen Metal layers never exhaust their drawable pool or
    /// stall the main thread.
    func show(_ frame: TerminalFrame?, on standing: TerminalGround?) {
        guard frame != shown || standing != self.standing else { return }
        shown = frame
        self.standing = standing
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

    /// The terminal has the keys from now on, or no longer: its cursor shows in its shape, its
    /// blink on, or hollow.
    func keys(_ now: Bool) {
        holdsKeys = now
        cursorOn = true
        blink?.cancel()
        blink = now ? blinker() : nil
        redraw()
    }

    /// Typing shows the cursor and starts its blink again.
    func typed() {
        guard holdsKeys else { return }
        keys(true)
    }

    /// Turns the cursor's blink while the frame shown asks for one.
    private func blinker() -> Task<Void, Never> {
        Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: Self.blinking)
                guard let self, !Task.isCancelled else { return }
                if shown?.cursor?.blinking == true {
                    cursorOn.toggle()
                    redraw()
                }
            }
        }
    }

    /// How the cursor shows now.
    private var cursorLook: CursorLook {
        guard holdsKeys else { return .hollow }
        return shown?.cursor?.blinking == true && !cursorOn ? .off : .shown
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

    /// Back on the screen, it's drawn again at once.
    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil {
            drawnState = nil
            redraw()
        }
    }

    /// What the layer asks at the update it was marked for: the drawing.
    override func display(_ layer: CALayer) {
        draw()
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
            standing: standing,
            bounds: bounds.size,
            screen: screen,
            pointSize: pointSize,
            selection: selectionColor,
            cursor: cursorLook
        )
        if !needsDraw, state == drawnState { return }
        let drawable = CGSize(
            width: max(1, (bounds.width * screen).rounded()),
            height: max(1, (bounds.height * screen).rounded())
        )
        guard let background = standing?.color ?? colors?.background else { return }
        syncLayer(contentsScale: screen, drawable: drawable, background: background)
        guard let frame = shown, let standing else {
            return clear(gpu, to: background, state: state)
        }
        let size = fontSize(for: frame)
        guard let atlas = GlyphAtlas.of(pointSize: size, scale: screen, device: gpu.device) else {
            return
        }
        let renderer = renderer ?? FrameRenderer(atlas: atlas, gpu: gpu)
        renderer.use(atlas)
        self.renderer = renderer
        guard let target = metalLayer.nextDrawable(), let buffer = gpu.queue.makeCommandBuffer()
        else {
            needsDraw = true
            if visible { redraw() }
            return
        }
        let drawing = TerminalSignposts.drawing()
        renderer.encode(
            frame,
            as: FrameLook(standing: standing, selection: selectionColor, cursor: state.cursor),
            into: target.texture,
            on: buffer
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
    private func clear(_ gpu: TerminalGPU, to background: RGB, state: DrawnState) {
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
        pass.colorAttachments[0].clearColor = background.clear
        buffer.makeRenderCommandEncoder(descriptor: pass)?.endEncoding()
        buffer.present(target)
        buffer.commit()
        needsDraw = false
        drawnState = state
    }

    /// The font size `frame`'s grid is drawn in: the view's own, or for a grid another device
    /// leads, the size whose cells fit its columns in the view's width
    /// (`CellMetrics.pointSize(fitting:in:from:scale:)`), kept while they and the width stay.
    private func fontSize(for frame: TerminalFrame) -> CGFloat {
        guard frame.flags.contains(.leadsElsewhere), frame.cols > 0 else {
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

    /// How selected text is drawn: the theme's selection ground, solid, and its selected text's
    /// colour, as the Mac draws a selection; nothing before the core gives a theme, when there's no
    /// screen to select on.
    private var selection: SelectionLook {
        guard let colors else { return SelectionLook(ground: .zero, text: nil) }
        let ground = colors.selectionBackground
        return SelectionLook(
            ground: SIMD4(ground.red, ground.green, ground.blue, 255),
            text: colors.selectionForeground
        )
    }
}

extension CADisplayLink {
    /// A link calling `step` at each refresh of the display, `atLeast` a second and as many as 120,
    /// until it's invalidated.
    @MainActor
    static func running(atLeast: Float, _ step: @escaping () -> Void) -> CADisplayLink {
        let link = CADisplayLink(target: LinkTarget(step), selector: #selector(LinkTarget.step))
        link.preferredFrameRateRange = .init(minimum: atLeast, maximum: 120, preferred: 120)
        link.add(to: .main, forMode: .common)
        return link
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
