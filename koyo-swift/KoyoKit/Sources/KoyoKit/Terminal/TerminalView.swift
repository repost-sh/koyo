import KoyoPhone
import KoyoWire
import UIKit

/// A terminal's screen (`docs/terminals.md` 10): draws the newest frame of its session, tells
/// the session the grid its size holds on every layout (a turn, the keyboard coming or going, a
/// larger text size, another font size in Settings), and sends what's typed through `input`:
/// the soft keyboard through `UIKeyInput`, a hardware keyboard's other keys through presses.
/// Touched, it takes the keys and the keyboard; shown taking them, it takes the keyboard. A finger
/// dragging it up and down puts the keyboard away, turns its wheel (`Wheel`), and let go, glides
/// on as a scroll view does (`Glide`), until it's touched again or something is typed into it; a
/// drag across, or of two fingers, goes on to what pages and pinches. Its frames are drawn on the
/// GPU (`TerminalCanvas`); when another device leads the size, its grid is drawn in the font size
/// that fits it to the view's width.
final class TerminalView: TerminalCanvas, UIKeyInput, UIGestureRecognizerDelegate {
    let session: TerminalSession
    private let input: TerminalInput
    private var metrics: CellMetrics
    /// The font's size before Dynamic Type scales it.
    private var basePointSize: CGFloat
    private let drag = UIPanGestureRecognizer()
    /// The wheel the drag under way or the glide after it turns.
    private var wheel: Wheel?
    private var gliding: Gliding?

    /// The glide after a flick: from when the finger let go, how far it has gone, and the display
    /// link that steps it.
    private struct Gliding {
        let glide: Glide
        let start: CFTimeInterval
        var gone: CGFloat = 0
        let link: CADisplayLink
    }

    init(session: TerminalSession, input: TerminalInput, name: String, pointSize: CGFloat) {
        self.session = session
        self.input = input
        basePointSize = pointSize
        let font = Self.font(pointSize)
        metrics = CellMetrics(font: font, scale: UITraitCollection.current.displayScale)
        super.init(pointSize: font.pointSize, fit: .own)
        isAccessibilityElement = true
        accessibilityIdentifier = "terminal"
        accessibilityLabel = name
        accessibilityTraits = [.allowsDirectInteraction, .updatesFrequently]
        addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped)))
        drag.addTarget(self, action: #selector(dragged))
        drag.maximumNumberOfTouches = 1
        drag.delegate = self
        addGestureRecognizer(drag)
        session.shown = { [weak self] _ in self?.showSession() }
        showSession()
        input.shows(self)
        registerForTraitChanges([
            UITraitPreferredContentSizeCategory.self, UITraitDisplayScale.self,
        ]) {
            (view: TerminalView, _) in view.fontChanged()
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    private static func font(_ pointSize: CGFloat) -> UIFont {
        UIFont.monospacedSystemFont(ofSize: scaled(pointSize), weight: .regular)
    }

    /// Draws with the font `pointSize` before Dynamic Type scales it.
    func size(_ pointSize: CGFloat) {
        guard pointSize != basePointSize else { return }
        basePointSize = pointSize
        fontChanged()
    }

    private func fontChanged() {
        let font = Self.font(basePointSize)
        metrics = CellMetrics(font: font, scale: traitCollection.displayScale)
        resize(pointSize: font.pointSize)
        setNeedsLayout()
    }

    private func showSession() {
        accessibilityValue = session.frame?.text
        show(session.frame)
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard bounds.width > 0, bounds.height > 0 else { return }
        session.layOut(metrics.grid(fitting: bounds.size, scale: traitCollection.displayScale))
    }

    /// Shown taking the keys, it has the keyboard: a terminal is for typing into. Gone from the
    /// screen, it glides no more.
    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil { settle() }
        if window != nil, input.takesKeyboard(session.key) { becomeFirstResponder() }
    }

    @objc private func tapped() {
        input.focus(on: self)
    }

    /// `act`, typed into it: any glide stops, so what's typed shows at the bottom it brings the
    /// screen back to.
    func type(_ act: TerminalAct) {
        settle()
        session.input(act)
    }

    /// A drag turns the wheel only up and down, a drag across going on to what pages across; which
    /// way it goes is how the finger moves as it sets out, since UIKit counts its translation from
    /// there. Every other gesture is the view's as ever.
    override func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
        guard recognizer === drag else { return super.gestureRecognizerShouldBegin(recognizer) }
        let speed = drag.velocity(in: self)
        return abs(speed.y) > abs(speed.x)
    }

    /// A touch stops a glide, as it stops a scroll view's.
    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        settle()
        super.touchesBegan(touches, with: event)
    }

    /// The drag: setting out, the keyboard put away and the wheel over the cell it set out from,
    /// the way it went to begin with left out as a scroll view leaves it out; each move turning
    /// it; let go, gliding on.
    @objc private func dragged() {
        switch drag.state {
        case .began:
            settle()
            input.dismissKeyboard()
            let moved = drag.translation(in: self)
            let from = drag.location(in: self)
            let start = CGPoint(x: from.x - moved.x, y: from.y - moved.y)
            wheel = session.frame.flatMap { frame in
                cell.map { Wheel(over: start, cell: $0, cols: frame.cols, rows: frame.rows) }
            }
            drag.setTranslation(.zero, in: self)
        case .changed:
            turn(drag.translation(in: self).y)
            drag.setTranslation(.zero, in: self)
        case .ended:
            turn(drag.translation(in: self).y)
            glide(Glide(speed: drag.velocity(in: self).y))
        default:
            wheel = nil
        }
    }

    /// Turns the wheel as far as the finger went `points` down, and tells the terminal the whole
    /// rows that came to.
    private func turn(_ points: CGFloat) {
        guard var wheel else { return }
        let rows = wheel.turn(points)
        self.wheel = wheel
        if rows != 0 { session.input(.wheel(rows: rows, col: wheel.col, row: wheel.row)) }
    }

    /// Glides on as `glide` goes, a step each display refresh, unless it's over as it starts.
    private func glide(_ glide: Glide) {
        guard !glide.isOver(after: 0) else { return }
        let link = CADisplayLink(
            target: LinkTarget { [weak self] in self?.glided() },
            selector: #selector(LinkTarget.step)
        )
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 120, preferred: 120)
        link.add(to: .main, forMode: .common)
        gliding = Gliding(glide: glide, start: CACurrentMediaTime(), link: link)
    }

    /// A display refresh into the glide: the wheel turned as far as it went since the last.
    private func glided() {
        guard var gliding else { return }
        let time = CACurrentMediaTime() - gliding.start
        let gone = gliding.glide.distance(after: time)
        turn(gone - gliding.gone)
        gliding.gone = gone
        self.gliding = gliding
        if gliding.glide.isOver(after: time) { settle() }
    }

    /// Stops the glide, if one is under way.
    private func settle() {
        gliding?.link.invalidate()
        gliding = nil
    }

    override var canBecomeFirstResponder: Bool { true }

    @discardableResult
    override func becomeFirstResponder() -> Bool {
        let became = super.becomeFirstResponder()
        if became { input.keyboard(true, in: self) }
        return became
    }

    @discardableResult
    override func resignFirstResponder() -> Bool {
        let resigned = super.resignFirstResponder()
        if resigned { input.keyboard(false, in: self) }
        return resigned
    }

    var hasText: Bool { true }
    var autocorrectionType: UITextAutocorrectionType = .no
    var autocapitalizationType: UITextAutocapitalizationType = .none
    var spellCheckingType: UITextSpellCheckingType = .no
    var smartQuotesType: UITextSmartQuotesType = .no
    var smartDashesType: UITextSmartDashesType = .no
    var smartInsertDeleteType: UITextSmartInsertDeleteType = .no
    var keyboardType: UIKeyboardType = .asciiCapable

    func insertText(_ text: String) {
        input.press(.character(text))
    }

    func deleteBackward() {
        input.press(.named(.backspace))
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        var unhandled: Set<UIPress> = []
        for press in presses {
            if let key = press.key, let (pressed, modifiers) = KeyPress.hardware(key) {
                input.press(pressed, with: modifiers)
            } else {
                unhandled.insert(press)
            }
        }
        if !unhandled.isEmpty {
            super.pressesBegan(unhandled, with: event)
        }
    }

}
