import KoyoPhone
import KoyoWire
import UIKit

/// Native iOS text selection over a `TerminalView`: long-press selects a word with haptics and
/// drags to extend cell by cell; releasing reveals draggable start and end grabber handles synced
/// to the terminal engine's selected cells and presents the system `UIEditMenuInteraction` with
/// Copy and Paste.
@MainActor
final class TerminalSelection: NSObject, @MainActor UIEditMenuInteractionDelegate,
    @MainActor UIGestureRecognizerDelegate
{
    /// A cell coordinate on the terminal grid.
    struct Spot: Equatable {
        let col: Int
        let row: Int
    }

    private weak var view: TerminalView?
    private let session: TerminalSession
    private let input: TerminalInput
    private let longPress = UILongPressGestureRecognizer()
    private let startPan = UIPanGestureRecognizer()
    private let endPan = UIPanGestureRecognizer()
    private lazy var editMenu = UIEditMenuInteraction(delegate: self)
    private let startHandle = SelectionHandle(edge: .start)
    private let endHandle = SelectionHandle(edge: .end)
    private let impact = UIImpactFeedbackGenerator(style: .medium)
    private let copiedFeedback = UINotificationFeedbackGenerator()

    private struct Placed: Equatable {
        let start: Spot
        let end: Spot
        let width: CGFloat
        let height: CGFloat
    }

    private(set) var active = false
    private(set) var dragging = false
    private var anchor: Spot?
    private var head: Spot?
    private var placed: Placed?
    private var menuPending = false
    private var seenSelected = false
    private var blankCheck: Task<Void, Never>?
    private var pausedScrollViews: [Weak<UIScrollView>] = []

    init(view: TerminalView, session: TerminalSession, input: TerminalInput) {
        self.view = view
        self.session = session
        self.input = input
        super.init()
        longPress.minimumPressDuration = 0.35
        longPress.allowableMovement = 12
        longPress.delegate = self
        longPress.addTarget(self, action: #selector(handleLongPress(_:)))
        view.addGestureRecognizer(longPress)
        view.addInteraction(editMenu)
        configure(handle: startHandle, pan: startPan, action: #selector(handleStartDrag(_:)))
        configure(handle: endHandle, pan: endPan, action: #selector(handleEndDrag(_:)))
    }

    /// Whether `hitView` belongs to one of the selection grabber handles.
    func owns(_ hitView: UIView?) -> Bool {
        guard let hitView else { return false }
        return hitView.isDescendant(of: startHandle) || hitView.isDescendant(of: endHandle)
    }

    /// Cancels and hides any active selection on the view and in the terminal engine.
    func clear(notifyEngine: Bool = true) {
        cancelBlankCheck()
        endDrag()
        guard active || !startHandle.isHidden || !endHandle.isHidden else { return }
        active = false
        seenSelected = false
        anchor = nil
        head = nil
        placed = nil
        menuPending = false
        editMenu.dismissMenu()
        startHandle.isHidden = true
        endHandle.isHidden = true
        if notifyEngine { session.clearSelection() }
    }

    /// Hides the edit menu while the user scrolls the terminal.
    func dismissMenu() {
        menuPending = false
        editMenu.dismissMenu()
    }

    /// Updates handle frames from the latest rendered `TerminalFrame` and presents the edit menu
    /// if a gesture just finished waiting for the engine's selection frame.
    func sync() {
        guard active, let view, let frame = session.frame, let cell = view.cell else {
            startHandle.isHidden = true
            endHandle.isHidden = true
            return
        }
        guard let bounds = Self.selectedSpan(in: frame) else {
            if !dragging {
                startHandle.isHidden = true
                endHandle.isHidden = true
                placed = nil
                if seenSelected { clear(notifyEngine: false) }
            }
            return
        }
        seenSelected = true
        cancelBlankCheck()
        position(bounds: bounds, cell: cell)
        if menuPending && !dragging {
            menuPending = false
            presentMenu(for: bounds, cell: cell)
        }
    }

    /// Copies the active selection to the system pasteboard and clears the selection.
    func copySelection() {
        guard active else { return }
        Task { [weak self] in
            guard let self else { return }
            let text = await self.session.copy()
            guard let text, !text.isEmpty else { return }
            UIPasteboard.general.string = text
            if self.input.haptics { self.copiedFeedback.notificationOccurred(.success) }
            self.clear()
        }
    }

    private func configure(handle: SelectionHandle, pan: UIPanGestureRecognizer, action: Selector) {
        guard let view else { return }
        handle.isHidden = true
        pan.maximumNumberOfTouches = 1
        pan.delegate = self
        pan.addTarget(self, action: action)
        handle.addGestureRecognizer(pan)
        view.addSubview(handle)
    }

    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldBeRequiredToFailBy otherGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        guard gestureRecognizer === startPan || gestureRecognizer === endPan else { return false }
        return otherGestureRecognizer is UIPanGestureRecognizer
    }

    private func pauseEnclosingScrollViews() {
        guard pausedScrollViews.isEmpty else { return }
        var current = view?.superview
        while let ancestor = current {
            if let scroll = ancestor as? UIScrollView, scroll.isScrollEnabled {
                scroll.isScrollEnabled = false
                pausedScrollViews.append(Weak(scroll))
            }
            current = ancestor.superview
        }
    }

    private func endDrag() {
        dragging = false
        for held in pausedScrollViews {
            held.value?.isScrollEnabled = true
        }
        pausedScrollViews.removeAll()
    }

    private func cancelBlankCheck() {
        blankCheck?.cancel()
        blankCheck = nil
    }

    private func scheduleBlankCheck() {
        cancelBlankCheck()
        blankCheck = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(160))
            guard !Task.isCancelled, let self else { return }
            if self.active, !self.dragging, !self.seenSelected {
                self.clear(notifyEngine: false)
            }
        }
    }

    @objc private func handleLongPress(_ gesture: UILongPressGestureRecognizer) {
        guard let view, let spot = spot(at: gesture.location(in: view)) else {
            if gesture.state == .ended || gesture.state == .cancelled || gesture.state == .failed {
                endDrag()
            }
            return
        }
        switch gesture.state {
        case .began:
            cancelBlankCheck()
            if input.haptics { impact.impactOccurred() }
            editMenu.dismissMenu()
            active = true
            dragging = true
            seenSelected = false
            menuPending = false
            anchor = spot
            head = spot
            pauseEnclosingScrollViews()
            session.select(anchor: (spot.col, spot.row), head: (spot.col, spot.row), unit: .word)
        case .changed:
            guard let anchor, spot != head else { return }
            head = spot
            let unit: SelectUnit = spot == anchor ? .word : .cell
            session.select(anchor: (anchor.col, anchor.row), head: (spot.col, spot.row), unit: unit)
        case .ended:
            endDrag()
            menuPending = true
            sync()
            if !seenSelected { scheduleBlankCheck() }
        case .cancelled, .failed:
            endDrag()
            menuPending = false
            sync()
        default:
            break
        }
    }

    @objc private func handleStartDrag(_ gesture: UIPanGestureRecognizer) {
        dragHandle(gesture, isStart: true)
    }

    @objc private func handleEndDrag(_ gesture: UIPanGestureRecognizer) {
        dragHandle(gesture, isStart: false)
    }

    private func dragHandle(_ gesture: UIPanGestureRecognizer, isStart: Bool) {
        guard let view, let frame = session.frame else {
            if gesture.state == .ended || gesture.state == .cancelled || gesture.state == .failed {
                endDrag()
            }
            return
        }
        switch gesture.state {
        case .began:
            editMenu.dismissMenu()
            dragging = true
            menuPending = false
            pauseEnclosingScrollViews()
            if let span = Self.selectedSpan(in: frame) {
                anchor = isStart ? span.end : span.start
                head = isStart ? span.start : span.end
            } else if isStart {
                (anchor, head) = (head, anchor)
            }
        case .changed:
            guard let anchor, let moved = spot(at: gesture.location(in: view)), moved != head else {
                return
            }
            head = moved
            session.select(
                anchor: (anchor.col, anchor.row),
                head: (moved.col, moved.row),
                unit: .cell
            )
        case .ended, .cancelled, .failed:
            endDrag()
            menuPending = true
            sync()
        default:
            break
        }
    }

    private func spot(at point: CGPoint) -> Spot? {
        guard let view, let frame = session.frame, let cell = view.cell,
            frame.cols > 0, frame.rows > 0
        else { return nil }
        let at = cell.cell(under: point, cols: frame.cols, rows: frame.rows)
        return Spot(col: at.col, row: at.row)
    }

    private func position(bounds: (start: Spot, end: Spot), cell: CellMetrics) {
        guard let view else { return }
        let next = Placed(
            start: bounds.start,
            end: bounds.end,
            width: cell.width,
            height: cell.height
        )
        let wasHidden = startHandle.isHidden || endHandle.isHidden
        guard next != placed || wasHidden else { return }
        placed = next
        let startX = CGFloat(bounds.start.col) * cell.width
        let startY = CGFloat(bounds.start.row) * cell.height
        let endX = CGFloat(bounds.end.col + 1) * cell.width
        let endY = CGFloat(bounds.end.row) * cell.height
        startHandle.place(x: startX, topY: startY, lineHeight: cell.height)
        endHandle.place(x: endX, topY: endY, lineHeight: cell.height)
        startHandle.isHidden = false
        endHandle.isHidden = false
        if wasHidden {
            view.bringSubviewToFront(startHandle)
            view.bringSubviewToFront(endHandle)
        }
    }

    private func presentMenu(for bounds: (start: Spot, end: Spot), cell: CellMetrics) {
        let minCol = bounds.start.row == bounds.end.row ? bounds.start.col : 0
        let maxCol = bounds.start.row == bounds.end.row ? bounds.end.col : bounds.start.col
        let midX = (CGFloat(minCol + maxCol + 1) * 0.5) * cell.width
        let topY = CGFloat(bounds.start.row) * cell.height
        let config = UIEditMenuConfiguration(
            identifier: nil,
            sourcePoint: CGPoint(x: midX, y: topY)
        )
        editMenu.presentEditMenu(with: config)
    }

    func editMenuInteraction(
        _ interaction: UIEditMenuInteraction,
        menuFor configuration: UIEditMenuConfiguration,
        suggestedActions: [UIMenuElement]
    ) -> UIMenu? {
        var actions: [UIAction] = [
            UIAction(title: Words.copy, image: UIImage(systemName: "doc.on.doc")) { [weak self] _ in
                self?.copySelection()
            }
        ]
        if UIPasteboard.general.hasStrings {
            actions.append(
                UIAction(title: Words.paste, image: UIImage(systemName: "doc.on.clipboard")) {
                    [weak self] _ in
                    self?.clear()
                    if let text = UIPasteboard.general.string {
                        self?.input.paste(text)
                    }
                }
            )
        }
        return UIMenu(children: actions)
    }

    /// Finds the first and last cells carrying `.selected` in `frame`.
    static func selectedSpan(in frame: TerminalFrame) -> (start: Spot, end: Spot)? {
        var first: Spot?
        var last: Spot?
        for (rowIndex, row) in frame.lines.enumerated() {
            for run in row.runs where run.attributes.contains(.selected) && !run.cells.isEmpty {
                let startCol = run.first
                let endCol = run.first + run.cells.count - 1
                if first == nil { first = Spot(col: startCol, row: rowIndex) }
                last = Spot(col: endCol, row: rowIndex)
            }
        }
        guard let first, let last else { return nil }
        return (first, last)
    }
}

/// A native-style teardrop selection handle with a generous touch target.
private final class SelectionHandle: UIView {
    enum Edge {
        case start
        case end
    }

    private let edge: Edge
    private let bar = UIView()
    private let knob = UIView()

    private static let hitWidth: CGFloat = 44
    private static let knobDiameter: CGFloat = 11
    private static let barWidth: CGFloat = 2

    init(edge: Edge) {
        self.edge = edge
        super.init(frame: .zero)
        isUserInteractionEnabled = true
        backgroundColor = .clear
        bar.layer.cornerRadius = Self.barWidth / 2
        knob.layer.cornerRadius = Self.knobDiameter / 2
        addSubview(bar)
        addSubview(knob)
        applyTint()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func tintColorDidChange() {
        super.tintColorDidChange()
        applyTint()
    }

    private func applyTint() {
        bar.backgroundColor = tintColor
        knob.backgroundColor = tintColor
    }

    func place(x: CGFloat, topY: CGFloat, lineHeight: CGFloat) {
        let extra = Self.knobDiameter + 12
        let height = lineHeight + extra * 2
        frame = CGRect(
            x: x - Self.hitWidth / 2,
            y: topY - extra,
            width: Self.hitWidth,
            height: height
        )
        let centerX = Self.hitWidth / 2
        bar.frame = CGRect(
            x: centerX - Self.barWidth / 2,
            y: extra,
            width: Self.barWidth,
            height: lineHeight
        )
        let knobY =
            switch edge {
            case .start: extra - Self.knobDiameter + 1
            case .end: extra + lineHeight - 1
            }
        knob.frame = CGRect(
            x: centerX - Self.knobDiameter / 2,
            y: knobY,
            width: Self.knobDiameter,
            height: Self.knobDiameter
        )
    }
}
