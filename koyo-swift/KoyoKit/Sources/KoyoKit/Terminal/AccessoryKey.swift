import CoreGraphics

/// A key of the key bar's middle capsule, in the order it shows them: what it shows, what
/// VoiceOver calls it, and what it presses. Control, Option and Shift are held for the next key
/// instead, and Paste types what the clipboard holds.
enum AccessoryKey: String, CaseIterable, Hashable, Sendable {
    case esc, ctrl, alt, shift, right, tab, tilde, pipe, slash, dash, backspace, paste

    /// The symbol it shows, for the keys drawn as one.
    var symbol: String? {
        switch self {
        case .esc: "escape"
        case .ctrl: "control"
        case .alt: "option"
        case .shift: "shift"
        case .right: "arrow.right"
        case .tab: "arrow.right.to.line"
        case .backspace: "delete.left"
        case .paste: "doc.on.clipboard"
        case .tilde, .pipe, .slash, .dash: nil
        }
    }

    /// The character it shows, for the keys drawn as theirs.
    var glyph: String {
        switch self {
        case .tilde: "~"
        case .pipe: "|"
        case .slash: "/"
        case .dash: "-"
        default: ""
        }
    }

    /// The modifier it holds for the next key, for the three that hold one.
    var holds: HeldModifiers? {
        switch self {
        case .ctrl: .ctrl
        case .alt: .alt
        case .shift: .shift
        default: nil
        }
    }

    /// The key it presses; nil for the modifiers and Paste.
    var press: KeyPress? {
        switch self {
        case .esc: .named(.esc)
        case .right: .named(.right)
        case .tab: .named(.tab)
        case .tilde: .character("~")
        case .pipe: .character("|")
        case .slash: .character("/")
        case .dash: .character("-")
        case .backspace: .named(.backspace)
        case .ctrl, .alt, .shift, .paste: nil
        }
    }
}

/// An arrow of the key bar's D-pad.
enum Arrow: String, CaseIterable, Hashable, Sendable {
    case up, down, left, right

    /// The key it presses.
    var press: KeyPress {
        switch self {
        case .up: .named(.up)
        case .down: .named(.down)
        case .left: .named(.left)
        case .right: .named(.right)
        }
    }

    /// The arrow a touch `offset` from the D-pad's middle points: the way it leans most, once
    /// it's further than `still` from the middle; none within it.
    init?(offset: CGVector, still: CGFloat) {
        guard max(abs(offset.dx), abs(offset.dy)) > still else { return nil }
        if abs(offset.dx) > abs(offset.dy) {
            self = offset.dx > 0 ? .right : .left
        } else {
            self = offset.dy > 0 ? .down : .up
        }
    }
}
