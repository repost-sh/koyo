import KoyoPhone
import KoyoWire
import UIKit

/// A terminal's screen (`docs/terminals.md` 10): draws the newest frame of its session, tells the
/// session the grid its size holds on every layout (a turn, the keyboard coming or going, a larger
/// text size, another font size in Settings, a pinch), and sends what's typed through `input`: the
/// soft keyboard through `UIKeyInput`, a hardware keyboard's other keys through presses. Touched,
/// it takes the keys and the keyboard, unless its program tracks the mouse, which is told of the
/// touch as a click at its cell, as of the Mac's click; shown taking them, it takes the keyboard. A
/// finger dragging it up and down drags a scroll view of nothing over it, whose every move turns
/// its wheel (`Wheel`): let go, it glides on as any scroll view does, until it's touched again or
/// something is typed into it, and a drag down into the keyboard takes the keyboard with it. A drag
/// across goes on to what pages, and two fingers pinch its font larger or smaller
/// (`TerminalPinch`). Its frames are drawn on the GPU (`TerminalCanvas`); when another device leads
/// the size, its grid is drawn in the font size that fits it to the view's width.
final class TerminalView: TerminalCanvas, UIKeyInput, UIScrollViewDelegate,
    UIGestureRecognizerDelegate
{
    let session: TerminalSession
    private let input: TerminalInput
    private var metrics: CellMetrics
    /// The font's size before Dynamic Type scales it.
    private var basePointSize: CGFloat
    /// How engaged the pane itself is in its tab/pager, independent of app foreground state.
    private var paneEngagement: TerminalSession.Engagement
    /// Whether the app is currently active in the foreground.
    private var appActive: Bool
    /// Combined pane and foreground engagement mirrored to `session`.
    private var effectiveEngagement: TerminalSession.Engagement {
        guard paneEngagement != .inactive else { return .inactive }
        return paneEngagement == .focused && appActive ? .focused : .background
    }
    /// Single-tap recognizer that focuses the keyboard and clicks mouse-tracking TUIs.
    private let tap = UITapGestureRecognizer()
    /// What a finger drags up and down: a scroll view of nothing, farther than any drag goes.
    private let scroller = TerminalScroller()
    /// Text selection gestures, grabber handles, and the native Copy/Paste edit menu.
    private var selection: TerminalSelection?
    /// The pinch that sizes its font.
    private var pinch: TerminalPinch?
    /// Where the scroller was last, which its next move turns the wheel from.
    private var scrolled: CGFloat = 0
    /// The wheel the drag under way or the glide after it turns.
    private var wheel: Wheel?
    /// Fallback accessibility label when `session.liveName` is not yet listed.
    private var fallbackName: String

    /// How far the scroller goes, in points, from its middle, where it rests, to each end.
    private static let reach: CGFloat = 500_000

    init(
        session: TerminalSession,
        input: TerminalInput,
        name: String,
        pointSize: CGFloat,
        sizing: FontSizing,
        engagement: TerminalSession.Engagement = .focused,
        visible: Bool = true
    ) {
        self.session = session
        self.input = input
        paneEngagement = engagement
        appActive = UIApplication.shared.applicationState == .active
        fallbackName = name
        basePointSize = pointSize
        let font = Self.font(pointSize)
        metrics = CellMetrics(font: font, scale: UITraitCollection.current.displayScale)
        super.init(pointSize: font.pointSize)
        setVisible(visible)
        session.setEngagement(effectiveEngagement)
        let center = NotificationCenter.default
        center.addObserver(
            self,
            selector: #selector(appDidBecomeActive),
            name: UIApplication.didBecomeActiveNotification,
            object: nil
        )
        center.addObserver(
            self,
            selector: #selector(appWillResignActive),
            name: UIApplication.willResignActiveNotification,
            object: nil
        )
        isAccessibilityElement = true
        accessibilityIdentifier = "terminal"
        accessibilityTraits = [.allowsDirectInteraction, .updatesFrequently]
        tap.addTarget(self, action: #selector(tapped(_:)))
        tap.delegate = self
        addGestureRecognizer(tap)
        scroller.delegate = self
        scroller.delaysContentTouches = false
        scroller.showsVerticalScrollIndicator = false
        scroller.showsHorizontalScrollIndicator = false
        scroller.bounces = false
        scroller.scrollsToTop = false
        scroller.contentInsetAdjustmentBehavior = .never
        scroller.hideEdgeEffects()
        scroller.keyboardDismissMode = .interactive
        scroller.panGestureRecognizer.maximumNumberOfTouches = 1
        addSubview(scroller)
        let selection = TerminalSelection(view: self, session: session, input: input)
        self.selection = selection
        scroller.allowsVerticalPan = { [weak self] in !(self?.selecting ?? false) }
        pinch = TerminalPinch(view: self, session: session, input: input, sizing: sizing)
        session.shown = { [weak self] _ in self?.showSession() }
        showSession()
        input.shows(self, active: engagement != .inactive)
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

    /// Updates this pane's engagement, clearing local scroll/selection UI when leaving focus and
    /// delegating attach, resize, and lead state transitions to `session`.
    func setEngagement(_ next: TerminalSession.Engagement) {
        guard next != paneEngagement else { return }
        paneEngagement = next
        syncEngagement()
    }

    @objc private func appDidBecomeActive() {
        guard !appActive else { return }
        appActive = true
        syncEngagement()
    }

    @objc private func appWillResignActive() {
        guard appActive else { return }
        appActive = false
        syncEngagement()
    }

    private func syncEngagement() {
        let effective = effectiveEngagement
        if effective != .focused {
            settle()
            selection?.clear(notifyEngine: false)
        }
        session.setEngagement(effective)
    }

    /// Whether text is being selected, when no scroll nor pinch sets out.
    var selecting: Bool { selection?.dragging ?? false }

    /// A pinch setting out, `pinch`'s: any scroll or selection under way ends, and the size it
    /// changes is this phone's, which takes the lead. The font size it sets out from, before
    /// Dynamic Type scales it.
    func beginPinch() -> CGFloat {
        settle()
        scroller.panGestureRecognizer.cancel()
        selection?.clear()
        session.lead()
        return basePointSize
    }

    /// Whether `gesture` is the drag that turns its wheel.
    func scrolls(with gesture: UIGestureRecognizer) -> Bool {
        gesture === scroller.panGestureRecognizer
    }

    private func fontChanged() {
        let font = Self.font(basePointSize)
        metrics = CellMetrics(font: font, scale: traitCollection.displayScale)
        resize(pointSize: font.pointSize)
        setNeedsLayout()
    }

    private func showSession() {
        show(session.frame, on: session.standing)
        selection?.sync()
    }

    /// The terminal's live name, resolved lazily so split panes do not observe host-wide list
    /// updates solely for accessibility.
    override var accessibilityLabel: String? {
        get { session.liveName ?? fallbackName }
        set { if let newValue { fallbackName = newValue } }
    }

    /// The screen's text, made only when it's asked for, as VoiceOver and the UI tests ask: a
    /// screen's text would cost every frame's drawing otherwise. Nothing else sets it.
    override var accessibilityValue: String? {
        get { session.frame?.text }
        set {}
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        scroller.frame = bounds
        scroller.contentSize = CGSize(width: bounds.width, height: bounds.height + 2 * Self.reach)
        if !scroller.isTracking, !scroller.isDecelerating { rest() }
        selection?.sync()
        guard bounds.width > 0, bounds.height > 0 else { return }
        session.layOut(metrics.grid(fitting: bounds.size, scale: traitCollection.displayScale))
    }

    /// Shown as the pane the person is on, it has the keyboard while they want it up
    /// (`TerminalInput.takesKeyboard`): carried to it as they move between panes with it up, never
    /// raised by a terminal opening. Gone from the screen, it glides no more.
    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil {
            settle()
            selection?.clear(notifyEngine: false)
        }
        if window != nil, effectiveEngagement == .focused, input.takesKeyboard(session.key) {
            becomeFirstResponder()
        }
    }

    /// A tap: clears any active text selection first; else focuses this pane for keyboard input,
    /// claims size and theme lead, and when the program tracks the mouse, also clicks the cell
    /// under the finger.
    @objc private func tapped(_ tap: UITapGestureRecognizer) {
        if selection?.active == true {
            selection?.clear()
            return
        }
        if !input.focus(on: self) { session.lead() }
        guard let frame = session.frame, frame.flags.contains(.mouseTracking), let cell else {
            return
        }
        let at = cell.cell(under: tap.location(in: self), cols: frame.cols, rows: frame.rows)
        type(.click(col: at.col, row: at.row))
    }

    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldReceive touch: UITouch
    )
        -> Bool
    {
        guard gestureRecognizer === tap else { return true }
        return !(selection?.owns(touch.view) ?? false)
    }

    /// `act`, typed into it: any glide stops and any text selection clears, so what's typed shows
    /// at the bottom it brings the screen back to.
    func type(_ act: TerminalAct) {
        settle()
        selection?.clear(notifyEngine: false)
        session.input(act)
    }

    /// A drag setting out: the wheel over the cell it set out from, the way it went to begin with
    /// left out, as the scroller leaves it out.
    func scrollViewWillBeginDragging(_ scrollView: UIScrollView) {
        selection?.dismissMenu()
        let drag = scrollView.panGestureRecognizer
        let moved = drag.translation(in: self)
        let from = drag.location(in: self)
        let start = CGPoint(x: from.x - moved.x, y: from.y - moved.y)
        wheel = session.frame.flatMap { frame in
            cell.map { Wheel(over: start, cell: $0, cols: frame.cols, rows: frame.rows) }
        }
    }

    /// The scroller moved, dragged or gliding: the wheel turned as far, the finger going down
    /// as the scroller goes up, and the terminal told the whole rows that came to.
    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        let now = scrollView.contentOffset.y
        let points = scrolled - now
        scrolled = now
        guard var wheel else { return }
        let rows = wheel.turn(points)
        self.wheel = wheel
        if rows != 0 { session.input(.wheel(rows: rows, col: wheel.col, row: wheel.row)) }
    }

    func scrollViewDidEndDragging(_ scrollView: UIScrollView, willDecelerate decelerate: Bool) {
        if !decelerate { rest() }
    }

    func scrollViewDidEndDecelerating(_ scrollView: UIScrollView) {
        rest()
    }

    /// Stops the glide, if one is under way.
    private func settle() {
        guard scroller.isDecelerating else { return }
        scroller.setContentOffset(scroller.contentOffset, animated: false)
        rest()
    }

    /// At rest: the wheel let go, and the scroller back in its middle, turning nothing.
    private func rest() {
        wheel = nil
        scrolled = Self.reach
        scroller.contentOffset = CGPoint(x: 0, y: Self.reach)
    }

    override var canBecomeFirstResponder: Bool { true }

    @discardableResult
    override func becomeFirstResponder() -> Bool {
        let became = super.becomeFirstResponder()
        if became {
            input.keyboard(true, in: self)
            session.lead()
            keys(true)
        }
        return became
    }

    @discardableResult
    override func resignFirstResponder() -> Bool {
        let resigned = super.resignFirstResponder()
        if resigned {
            input.keyboard(false, in: self)
            keys(false)
        }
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
        typed()
        input.press(.character(text))
    }

    func deleteBackward() {
        typed()
        input.press(.named(.backspace))
    }

    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(copy(_:)) { return selection?.active == true }
        return super.canPerformAction(action, withSender: sender)
    }

    override func copy(_ sender: Any?) {
        selection?.copySelection()
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        var unhandled: Set<UIPress> = []
        for press in presses {
            if let key = press.key, let (pressed, modifiers) = KeyPress.hardware(key) {
                typed()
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

extension UIGestureRecognizer {
    /// Ends the gesture under way, if one is, as the system does when it takes a touch away.
    fileprivate func cancel() {
        isEnabled = false
        isEnabled = true
    }
}

/// A vertical-only scroll view that declines horizontal drags and active text-selection drags so
/// horizontal pane paging captures on the very first pixel without fighting vertical scroll.
private final class TerminalScroller: UIScrollView {
    var allowsVerticalPan: () -> Bool = { true }

    override func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
        guard gestureRecognizer === panGestureRecognizer else {
            return super.gestureRecognizerShouldBegin(gestureRecognizer)
        }
        guard allowsVerticalPan() else { return false }
        let velocity = panGestureRecognizer.velocity(in: self)
        if abs(velocity.x) > abs(velocity.y) { return false }
        return super.gestureRecognizerShouldBegin(gestureRecognizer)
    }
}
