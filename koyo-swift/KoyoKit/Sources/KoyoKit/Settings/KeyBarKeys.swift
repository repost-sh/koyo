import SwiftUI

/// The keys of the key bar's middle capsule a person keeps, in the order they keep them, as
/// Settings stores them: their names, comma-separated. Every key, in the bar's own order, until
/// they change it.
struct KeyBarKeys: Equatable {
    /// The keys shown, in order.
    private(set) var shown: [AccessoryKey]

    static let all = KeyBarKeys(shown: AccessoryKey.allCases)

    init(shown: [AccessoryKey]) {
        self.shown = shown
    }

    /// The keys `stored` names, each once, in its order; a name this build doesn't know is
    /// passed over.
    init(stored: String) {
        var shown: [AccessoryKey] = []
        for name in stored.split(separator: ",") {
            if let key = AccessoryKey(rawValue: String(name)), !shown.contains(key) {
                shown.append(key)
            }
        }
        self.shown = shown
    }

    /// How Settings stores them.
    var stored: String { shown.map(\.rawValue).joined(separator: ",") }

    /// The keys put away, in the bar's own order.
    var hidden: [AccessoryKey] { AccessoryKey.allCases.filter { !shown.contains($0) } }

    mutating func move(from offsets: IndexSet, to offset: Int) {
        shown.move(fromOffsets: offsets, toOffset: offset)
    }

    /// `key` put away.
    mutating func hide(_ key: AccessoryKey) {
        shown.removeAll { $0 == key }
    }

    /// `key` brought back, at the end.
    mutating func show(_ key: AccessoryKey) {
        guard !shown.contains(key) else { return }
        shown.append(key)
    }
}
