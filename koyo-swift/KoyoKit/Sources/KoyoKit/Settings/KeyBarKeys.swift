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

/// The key bar's middle keys in Settings: those shown, in their order, which a person drags to
/// order and puts away, then those put away, which a touch brings back at the end.
struct KeyBarSettings: View {
    @AppStorage(Preferences.keys) private var stored = KeyBarKeys.all.stored

    var body: some View {
        let keys = KeyBarKeys(stored: stored)
        List {
            Section(Words.shownKeys) {
                ForEach(keys.shown, id: \.self) { key in
                    KeyRow(key: key)
                }
                .onMove { offsets, offset in change { $0.move(from: offsets, to: offset) } }
                .onDelete { offsets in
                    let gone = offsets.map { keys.shown[$0] }
                    change { keys in
                        for key in gone { keys.hide(key) }
                    }
                }
            }
            if !keys.hidden.isEmpty {
                Section(Words.hiddenKeys) {
                    ForEach(keys.hidden, id: \.self) { key in
                        Button {
                            change { $0.show(key) }
                        } label: {
                            KeyRow(key: key)
                        }
                        .accessibilityHint(Words.showKey)
                    }
                }
            }
        }
        .environment(\.editMode, .constant(.active))
        .navigationTitle(Words.keys)
        .navigationBarTitleDisplayMode(.inline)
    }

    private func change(_ change: (inout KeyBarKeys) -> Void) {
        var keys = KeyBarKeys(stored: stored)
        change(&keys)
        stored = keys.stored
    }
}

/// A key as Settings lists it: what it shows on the bar, and its name.
private struct KeyRow: View {
    let key: AccessoryKey

    var body: some View {
        HStack(spacing: 14) {
            Group {
                if let symbol = key.symbol {
                    Image(systemName: symbol)
                } else {
                    Text(key.glyph).font(.body.monospaced())
                }
            }
            .frame(width: 28)
            .accessibilityHidden(true)
            Text(key.accessibilityLabel)
        }
        .foregroundStyle(.primary)
    }
}
