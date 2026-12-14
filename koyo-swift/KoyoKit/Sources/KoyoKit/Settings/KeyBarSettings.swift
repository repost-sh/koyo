import SwiftUI

/// The key bar's middle keys in Settings: those shown, in their order, which a person drags to
/// order and puts away, then those put away, which a touch brings back at the end.
struct KeyBarSettings: View {
    @AppStorage(Preferences.keys) private var stored: String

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
            Text(Words.key(key))
        }
        .foregroundStyle(.primary)
    }
}
