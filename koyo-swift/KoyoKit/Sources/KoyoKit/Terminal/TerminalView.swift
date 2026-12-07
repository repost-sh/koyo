import UIKit

/// A terminal's screen and keyboard (`docs/terminals.md` 10): draws the newest frame of its
/// session, tells the session the grid its size holds on every layout (a turn, the keyboard
/// coming or going, a larger text size), and sends what's typed: the soft keyboard through
/// `UIKeyInput`, a hardware keyboard's other keys through presses, and the accessory row's.
/// When another device leads the size, its grid is drawn scaled to the view's width.
final class TerminalView: UIView, UIKeyInput {
    private let session: TerminalSession
    private let renderer: FrameRenderer
    private var metrics: CellMetrics
    private var held: HeldModifiers = [] {
        didSet { accessory.show(held: held) }
    }

    private lazy var accessory = AccessoryRow { [weak self] key in self?.pressed(key) }

    /// The size before Dynamic Type scales it.
    private static let pointSize: CGFloat = 13

    init(session: TerminalSession, name: String) {
        self.session = session
        let font = Self.font()
        renderer = FrameRenderer(font: font)
        metrics = CellMetrics(font: font, scale: UITraitCollection.current.displayScale)
        super.init(frame: .zero)
        isOpaque = true
        contentMode = .redraw
        isAccessibilityElement = true
        accessibilityIdentifier = "terminal"
        accessibilityLabel = name
        accessibilityTraits = [.allowsDirectInteraction, .updatesFrequently]
        addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped)))
        session.shown = { [weak self] _ in self?.redraw() }
        registerForTraitChanges([UITraitPreferredContentSizeCategory.self, UITraitDisplayScale.self]) {
            (view: TerminalView, _) in view.fontChanged()
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    private static func font() -> UIFont {
        let size = UIFontMetrics(forTextStyle: .body).scaledValue(for: pointSize)
        return UIFont.monospacedSystemFont(ofSize: size, weight: .regular)
    }

    private func fontChanged() {
        let font = Self.font()
        renderer.font = font
        metrics = CellMetrics(font: font, scale: traitCollection.displayScale)
        setNeedsLayout()
        setNeedsDisplay()
    }

    private func redraw() {
        accessibilityValue = session.frame?.text
        setNeedsDisplay()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard bounds.width > 0, bounds.height > 0 else { return }
        session.layOut(metrics.grid(fitting: bounds.size, scale: traitCollection.displayScale))
    }

    override func draw(_ rect: CGRect) {
        guard let context = UIGraphicsGetCurrentContext() else { return }
        guard let frame = session.frame else {
            context.setFillColor(UIColor.black.cgColor)
            context.fill(bounds)
            return
        }
        context.setFillColor(frame.background.cgColor)
        context.fill(bounds)
        let scale = metrics.scale(
            cols: frame.cols,
            leadsElsewhere: frame.flags.contains(.leadsElsewhere),
            viewWidth: bounds.width
        )
        context.saveGState()
        context.scaleBy(x: scale, y: scale)
        renderer.draw(frame, metrics: metrics, in: context, selection: tintColor.withAlphaComponent(0.35))
        context.restoreGState()
    }

    /// Shown, it takes the keyboard: a terminal is for typing into.
    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil { becomeFirstResponder() }
    }

    @objc private func tapped() {
        becomeFirstResponder()
    }

    override var canBecomeFirstResponder: Bool { true }
    override var inputAccessoryView: UIView? { accessory }

    var hasText: Bool { true }
    var autocorrectionType: UITextAutocorrectionType = .no
    var autocapitalizationType: UITextAutocapitalizationType = .none
    var spellCheckingType: UITextSpellCheckingType = .no
    var smartQuotesType: UITextSmartQuotesType = .no
    var smartDashesType: UITextSmartDashesType = .no
    var smartInsertDeleteType: UITextSmartInsertDeleteType = .no
    var keyboardType: UIKeyboardType = .asciiCapable

    func insertText(_ text: String) {
        press(.character(text))
    }

    func deleteBackward() {
        press(.named("backspace"))
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        var unhandled: Set<UIPress> = []
        for press in presses {
            if let key = press.key, let (pressed, modifiers) = KeyPress.hardware(key) {
                session.input(pressed.act(held: modifiers.union(held)))
                held = []
            } else {
                unhandled.insert(press)
            }
        }
        if !unhandled.isEmpty {
            super.pressesBegan(unhandled, with: event)
        }
    }

    private func press(_ key: KeyPress) {
        session.input(key.act(held: held))
        held = []
    }

    private func pressed(_ key: AccessoryKey) {
        if let holds = key.holds {
            held.formSymmetricDifference(holds)
        } else if let press = key.press {
            self.press(press)
        } else if let text = UIPasteboard.general.string {
            session.input(.paste(text))
            held = []
        }
    }
}

/// The row above the soft keyboard: the keys a phone's keyboard lacks, Control and Option held
/// for the next key and shown held, and Paste.
final class AccessoryRow: UIInputView {
    private var buttons: [AccessoryKey: UIButton] = [:]

    init(pressed: @escaping (AccessoryKey) -> Void) {
        super.init(frame: CGRect(x: 0, y: 0, width: 0, height: 44), inputViewStyle: .keyboard)
        allowsSelfSizing = true
        let row = UIStackView()
        row.axis = .horizontal
        row.spacing = 6
        row.translatesAutoresizingMaskIntoConstraints = false
        for key in AccessoryKey.allCases {
            var look = UIButton.Configuration.gray()
            look.title = key.title
            look.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { attributes in
                var attributes = attributes
                attributes.font = UIFont.preferredFont(forTextStyle: .body)
                return attributes
            }
            let button = UIButton(configuration: look, primaryAction: UIAction { _ in pressed(key) })
            button.accessibilityLabel = key.accessibilityLabel
            button.accessibilityIdentifier = "key-\(key)"
            buttons[key] = button
            row.addArrangedSubview(button)
        }
        let scroll = UIScrollView()
        scroll.showsHorizontalScrollIndicator = false
        scroll.translatesAutoresizingMaskIntoConstraints = false
        scroll.addSubview(row)
        addSubview(scroll)
        NSLayoutConstraint.activate([
            scroll.leadingAnchor.constraint(equalTo: safeAreaLayoutGuide.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: safeAreaLayoutGuide.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: topAnchor),
            scroll.bottomAnchor.constraint(equalTo: bottomAnchor),
            row.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor, constant: 8),
            row.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor, constant: -8),
            row.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor, constant: 4),
            row.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor, constant: -4),
            row.heightAnchor.constraint(equalTo: scroll.frameLayoutGuide.heightAnchor, constant: -8),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    /// Shows Control and Option held or not.
    func show(held: HeldModifiers) {
        for key in AccessoryKey.allCases {
            guard let holds = key.holds, let button = buttons[key] else { continue }
            let on = held.contains(holds)
            button.configuration?.baseBackgroundColor = on ? button.tintColor : nil
            button.configuration?.baseForegroundColor = on ? .systemBackground : nil
            button.accessibilityTraits = on ? [.button, .selected] : .button
        }
    }
}
