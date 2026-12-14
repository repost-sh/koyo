import UIKit

/// A terminal's screen (`docs/terminals.md` 10): draws the newest frame of its session, tells
/// the session the grid its size holds on every layout (a turn, the keyboard coming or going, a
/// larger text size, another font size in Settings), and sends what's typed through `input`:
/// the soft keyboard through `UIKeyInput`, a hardware keyboard's other keys through presses.
/// Touched, it takes the keys and the keyboard; shown taking them, it takes the keyboard. Its
/// frames are drawn on the GPU (`TerminalCanvas`); when another device leads the size, its grid
/// is drawn in the font size that fits it to the view's width.
final class TerminalView: TerminalCanvas, UIKeyInput {
    let session: TerminalSession
    private let input: TerminalInput
    private var metrics: CellMetrics
    /// The font's size before Dynamic Type scales it.
    private var basePointSize: CGFloat

    init(session: TerminalSession, input: TerminalInput, name: String, pointSize: CGFloat) {
        self.session = session
        self.input = input
        basePointSize = pointSize
        let font = Self.font(pointSize)
        metrics = CellMetrics(font: font, scale: UITraitCollection.current.displayScale)
        super.init(pointSize: font.pointSize, fit: .own)
        placeholder = Palette.canvasShade
        isAccessibilityElement = true
        accessibilityIdentifier = "terminal"
        accessibilityLabel = name
        accessibilityTraits = [.allowsDirectInteraction, .updatesFrequently]
        addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped)))
        session.shown = { [weak self] _ in self?.showSession() }
        showSession()
        input.shows(self)
        registerForTraitChanges([UITraitPreferredContentSizeCategory.self, UITraitDisplayScale.self]) {
            (view: TerminalView, _) in view.fontChanged()
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    private static func font(_ pointSize: CGFloat) -> UIFont {
        let size = UIFontMetrics(forTextStyle: .body).scaledValue(for: pointSize)
        return UIFont.monospacedSystemFont(ofSize: size, weight: .regular)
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

    /// Shown taking the keys, it has the keyboard: a terminal is for typing into.
    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil, input.takesKeyboard(session.key) { becomeFirstResponder() }
    }

    @objc private func tapped() {
        input.focus(on: self)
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
        input.press(.named("backspace"))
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
