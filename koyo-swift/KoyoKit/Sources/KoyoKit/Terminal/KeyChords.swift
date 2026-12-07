import UIKit

/// The modifiers the accessory row holds for the next key, as the engine names them.
struct HeldModifiers: OptionSet, Hashable {
    let rawValue: Int

    static let ctrl = HeldModifiers(rawValue: 1)
    static let alt = HeldModifiers(rawValue: 1 << 1)
    static let shift = HeldModifiers(rawValue: 1 << 2)

    /// The chord's prefix the engine reads: `ctrl+`, `alt+`, `ctrl+alt+`.
    var prefix: String {
        [(HeldModifiers.ctrl, "ctrl+"), (.alt, "alt+"), (.shift, "shift+")]
            .filter { contains($0.0) }
            .map(\.1)
            .joined()
    }
}

/// A key pressed on the terminal: one the engine knows by a word (`esc`, `tab`, `up`), or a
/// character, from the soft keyboard, a hardware one, or the accessory row.
enum KeyPress: Hashable {
    case named(String)
    case character(String)

    /// What the core is asked to do for it with `held` down: a named key or a chord as a key,
    /// plain text typed, Return as the Enter key and a delete as Backspace.
    func act(held: HeldModifiers) -> TerminalAct {
        switch self {
        case .named(let name):
            return .key(held.prefix + name)
        case .character("\n"), .character("\r"):
            return .key(held.prefix + "enter")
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
        if let name = named[key.keyCode] {
            if flags.contains(.shift) { held.insert(.shift) }
            return (.named(name), held)
        }
        let typed = key.charactersIgnoringModifiers
        guard !held.isEmpty, typed.count == 1 else { return nil }
        return (.character(typed), held)
    }

    /// The keys the engine names by a word, by where they sit on a hardware keyboard.
    private static let named: [UIKeyboardHIDUsage: String] = [
        .keyboardUpArrow: "up",
        .keyboardDownArrow: "down",
        .keyboardLeftArrow: "left",
        .keyboardRightArrow: "right",
        .keyboardEscape: "esc",
        .keyboardTab: "tab",
        .keyboardReturnOrEnter: "enter",
        .keypadEnter: "enter",
        .keyboardDeleteOrBackspace: "backspace",
        .keyboardDeleteForward: "delete",
        .keyboardHome: "home",
        .keyboardEnd: "end",
        .keyboardPageUp: "pageup",
        .keyboardPageDown: "pagedown",
        .keyboardF1: "f1", .keyboardF2: "f2", .keyboardF3: "f3", .keyboardF4: "f4",
        .keyboardF5: "f5", .keyboardF6: "f6", .keyboardF7: "f7", .keyboardF8: "f8",
        .keyboardF9: "f9", .keyboardF10: "f10", .keyboardF11: "f11", .keyboardF12: "f12",
    ]
}

/// A key of the accessory row above the soft keyboard: what it shows, what VoiceOver calls it,
/// and what it presses. Control and Option are held for the next key instead.
enum AccessoryKey: CaseIterable, Hashable {
    case esc, tab, ctrl, alt, left, down, up, right, pipe, tilde, slash, dash, paste

    var title: String {
        switch self {
        case .esc: "esc"
        case .tab: "tab"
        case .ctrl: "ctrl"
        case .alt: "alt"
        case .left: "←"
        case .down: "↓"
        case .up: "↑"
        case .right: "→"
        case .pipe: "|"
        case .tilde: "~"
        case .slash: "/"
        case .dash: "-"
        case .paste: "Paste"
        }
    }

    var accessibilityLabel: String {
        switch self {
        case .esc: "Escape"
        case .tab: "Tab"
        case .ctrl: "Control"
        case .alt: "Option"
        case .left: "Left Arrow"
        case .down: "Down Arrow"
        case .up: "Up Arrow"
        case .right: "Right Arrow"
        case .pipe: "Vertical Bar"
        case .tilde: "Tilde"
        case .slash: "Slash"
        case .dash: "Hyphen"
        case .paste: "Paste"
        }
    }

    /// The modifier it holds for the next key, for the two that hold one.
    var holds: HeldModifiers? {
        switch self {
        case .ctrl: .ctrl
        case .alt: .alt
        default: nil
        }
    }

    /// The key it presses; nil for the modifiers and Paste.
    var press: KeyPress? {
        switch self {
        case .esc: .named("esc")
        case .tab: .named("tab")
        case .left: .named("left")
        case .down: .named("down")
        case .up: .named("up")
        case .right: .named("right")
        case .pipe: .character("|")
        case .tilde: .character("~")
        case .slash: .character("/")
        case .dash: .character("-")
        case .ctrl, .alt, .paste: nil
        }
    }
}
