import UIKit

/// The modifiers the key bar holds for the next key, as the engine names them.
struct HeldModifiers: OptionSet, Hashable {
    let rawValue: Int

    static let ctrl = HeldModifiers(rawValue: 1)
    static let alt = HeldModifiers(rawValue: 1 << 1)
    static let shift = HeldModifiers(rawValue: 1 << 2)

    /// The chord's prefix the engine reads: `ctrl+`, `alt+`, `shift+`, `ctrl+alt+`.
    var prefix: String {
        [(HeldModifiers.ctrl, "ctrl+"), (.alt, "alt+"), (.shift, "shift+")]
            .filter { contains($0.0) }
            .map(\.1)
            .joined()
    }
}

/// A key the engine knows by a word, which it reads as a chord with the modifiers before it:
/// `esc`, `tab`, `up`, `ctrl+up`.
enum NamedKey: String, Hashable, Sendable {
    case up, down, left, right
    case esc, tab, enter, backspace, delete
    case home, end, pageup, pagedown
    case f1, f2, f3, f4, f5, f6, f7, f8, f9, f10, f11, f12
}

/// A key pressed on the terminal: one the engine knows by a word, or a character, from the soft
/// keyboard, a hardware one, or the key bar.
enum KeyPress: Hashable {
    case named(NamedKey)
    case character(String)

    /// What the core is asked to do for it with `held` down: a named key or a chord as a key,
    /// plain text typed, Return as the Enter key and a delete as Backspace.
    func act(held: HeldModifiers) -> TerminalAct {
        switch self {
        case .named(let key):
            return .key(held.prefix + key.rawValue)
        case .character("\n"), .character("\r"):
            return .key(held.prefix + NamedKey.enter.rawValue)
        case .character(let text) where held.isEmpty || text.count != 1:
            return .type(text)
        case .character(let text):
            return .key(held.prefix + text)
        }
    }

    /// The key a hardware keyboard pressed, for the keys typing doesn't give: arrows, Escape,
    /// Tab, Return, the deletes, paging and function keys, and any character with Control or
    /// Option. Nil for what the system types as text, and for Command, which is the system's.
    @MainActor
    static func hardware(_ key: UIKey) -> (KeyPress, HeldModifiers)? {
        let flags = key.modifierFlags
        guard !flags.contains(.command) else { return nil }
        var held: HeldModifiers = []
        if flags.contains(.control) { held.insert(.ctrl) }
        if flags.contains(.alternate) { held.insert(.alt) }
        if let named = named[key.keyCode] {
            if flags.contains(.shift) { held.insert(.shift) }
            return (.named(named), held)
        }
        let typed = key.charactersIgnoringModifiers
        guard !held.isEmpty, typed.count == 1 else { return nil }
        return (.character(typed), held)
    }

    /// The keys the engine names by a word, by where they sit on a hardware keyboard.
    private static let named: [UIKeyboardHIDUsage: NamedKey] = [
        .keyboardUpArrow: .up,
        .keyboardDownArrow: .down,
        .keyboardLeftArrow: .left,
        .keyboardRightArrow: .right,
        .keyboardEscape: .esc,
        .keyboardTab: .tab,
        .keyboardReturnOrEnter: .enter,
        .keypadEnter: .enter,
        .keyboardDeleteOrBackspace: .backspace,
        .keyboardDeleteForward: .delete,
        .keyboardHome: .home,
        .keyboardEnd: .end,
        .keyboardPageUp: .pageup,
        .keyboardPageDown: .pagedown,
        .keyboardF1: .f1, .keyboardF2: .f2, .keyboardF3: .f3, .keyboardF4: .f4,
        .keyboardF5: .f5, .keyboardF6: .f6, .keyboardF7: .f7, .keyboardF8: .f8,
        .keyboardF9: .f9, .keyboardF10: .f10, .keyboardF11: .f11, .keyboardF12: .f12,
    ]
}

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

    var accessibilityLabel: String {
        switch self {
        case .esc: "Escape"
        case .ctrl: "Control"
        case .alt: "Option"
        case .shift: "Shift"
        case .right: "Right Arrow"
        case .tab: "Tab"
        case .tilde: "Tilde"
        case .pipe: "Vertical Bar"
        case .slash: "Slash"
        case .dash: "Hyphen"
        case .backspace: "Delete"
        case .paste: "Paste"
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

    var accessibilityLabel: String {
        switch self {
        case .up: "Up Arrow"
        case .down: "Down Arrow"
        case .left: "Left Arrow"
        case .right: "Right Arrow"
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
