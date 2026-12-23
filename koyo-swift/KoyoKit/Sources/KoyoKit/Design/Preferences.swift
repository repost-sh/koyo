import KoyoWire
import SwiftUI

/// A setting kept on this phone: the name it's kept by, and what it is until it's set.
struct Preference<Value: Sendable>: Sendable {
    let key: String
    let initial: Value
}

/// What a person sets in Settings, and what the phone keeps of what they said, kept on this phone
/// by the names the screens read them with.
enum Preferences {
    /// The terminal's font size, in points before Dynamic Type scales it.
    static let fontSize = Preference(key: "terminalFontSize", initial: 13.0)
    static let fontSizes = 9.0...24.0
    /// Whether each key of the key bar is felt.
    static let haptics = Preference(key: "keyHaptics", initial: true)
    /// The key bar's middle keys a person keeps, in their order (`KeyBarKeys`).
    static let keys = Preference(key: "keyBarKeys", initial: KeyBarKeys.all.stored)
    /// How much of what an agent did along the way a chat shows, by the name of the Mac's
    /// verbosity (`VerbosityPreset`).
    static let chatVerbosity = Preference(key: "chatVerbosity", initial: VerbosityPreset.normal)
    /// How tall the keyboard stood the last time it showed, whose place a chat's panel takes, with
    /// the iPhone held upright and sideways.
    static let keyboardHeight = Preference(
        key: "keyboardHeight",
        initial: Metrics.Panel.keyboard
    )
    static let keyboardHeightSideways = Preference(
        key: "keyboardHeightSideways",
        initial: Metrics.Panel.keyboardSideways
    )
    /// Whether the person said they have Tailscale, which the first screen asks.
    static let tailscaleAcknowledged = Preference(key: "tailscaleAcknowledged", initial: false)
}

extension AppStorage {
    /// The value of `preference`, its initial one until it's set.
    init(_ preference: Preference<Bool>) where Value == Bool {
        self.init(wrappedValue: preference.initial, preference.key)
    }

    /// The value of `preference`, its initial one until it's set.
    init(_ preference: Preference<Double>) where Value == Double {
        self.init(wrappedValue: preference.initial, preference.key)
    }

    /// The value of `preference`, its initial one until it's set.
    init(_ preference: Preference<String>) where Value == String {
        self.init(wrappedValue: preference.initial, preference.key)
    }

    /// The value of `preference`, one of a set kept by its name, its initial one until it's set.
    init(_ preference: Preference<Value>) where Value: RawRepresentable, Value.RawValue == String {
        self.init(wrappedValue: preference.initial, preference.key)
    }
}
