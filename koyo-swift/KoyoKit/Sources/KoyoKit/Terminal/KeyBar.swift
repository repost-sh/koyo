import SwiftUI

/// The keys a phone's keyboard lacks, floating over the terminal's bottom edge, above the soft
/// keyboard while it's up, in three glass capsules apart from each other: on the left the
/// shortcuts and Compose; in the middle `keys`, which scroll sideways, the capsule fading with
/// them at an edge with more beyond it, Control, Option and Shift shown held while they are; on
/// the right the D-pad and the soft keyboard's own key, which puts it away or brings it back.
struct KeyBar<Shortcuts: View>: View {
    let input: TerminalInput
    let keys: [AccessoryKey]
    let compose: () -> Void
    @ViewBuilder let shortcuts: () -> Shortcuts

    var body: some View {
        HStack(spacing: Metrics.Keys.gap) {
            HStack(spacing: 0) {
                Menu(content: shortcuts) {
                    KeyFace(symbol: "command")
                }
                .accessibilityLabel(Words.shortcuts)
                .accessibilityIdentifier("key-shortcuts")
                Button(action: compose) {
                    KeyFace(symbol: "square.and.pencil")
                }
                .accessibilityLabel(Words.compose)
                .accessibilityIdentifier("key-compose")
            }
            .padding(.horizontal, Metrics.Keys.sideInset)
            .glassCapsule()
            MiddleKeys(input: input, keys: keys)
            HStack(spacing: 0) {
                DPad(input: input)
                Button {
                    input.toggleKeyboard()
                } label: {
                    KeyFace(symbol: input.keyboard ? "keyboard.chevron.compact.down" : "keyboard")
                }
                .accessibilityLabel(input.keyboard ? Words.hideKeyboard : Words.showKeyboard)
                .accessibilityIdentifier("key-keyboard")
            }
            .padding(.horizontal, Metrics.Keys.sideInset)
            .glassCapsule()
        }
        .buttonStyle(.plain)
        .foregroundStyle(.primary)
        .frame(height: KeyFace.height)
        .padding(.horizontal, Metrics.Keys.edge)
        .padding(.vertical, 6)
    }
}

/// What a key shows: a symbol, or a character of its own, centred in the room a finger needs,
/// drawn filled while it's held.
struct KeyFace: View {
    var symbol: String?
    var glyph = ""
    var held = false
    var width = KeyFace.width
    var font = Metrics.Keys.symbol

    /// The room of a key of the bar's side capsules.
    static let width = Metrics.Keys.side
    /// The height of a key's room, and of the bar's capsules.
    static let height = Metrics.Keys.height

    var body: some View {
        Group {
            if let symbol {
                Image(systemName: symbol)
                    .font(font)
            } else {
                Text(glyph)
                    .font(Metrics.Keys.glyph)
            }
        }
        .foregroundStyle(held ? Color(uiColor: .systemBackground) : .primary)
        .frame(width: width - 4, height: KeyFace.height - 10)
        .background {
            if held {
                Capsule().fill(.primary)
            }
        }
        .frame(width: width, height: KeyFace.height)
        .contentShape(.rect)
    }
}

/// The middle capsule's keys, scrolling sideways on their glass, which fades with them at each
/// edge with more keys beyond it, as Rex's does: no rim there, only the keys going.
private struct MiddleKeys: View {
    let input: TerminalInput
    let keys: [AccessoryKey]
    @State private var more = Edges(before: false, after: true)

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 0) {
                ForEach(keys, id: \.self) { key in
                    Button {
                        input.tap(key)
                    } label: {
                        KeyFace(
                            symbol: key.symbol,
                            glyph: key.glyph,
                            held: held(key),
                            width: Metrics.Keys.middle
                        )
                    }
                    .accessibilityLabel(key.accessibilityLabel)
                    .accessibilityAddTraits(held(key) ? .isSelected : [])
                    .accessibilityIdentifier("key-\(key.rawValue)")
                }
            }
            .padding(.horizontal, 6)
        }
        .scrollIndicators(.hidden)
        .onScrollGeometryChange(for: Edges.self) { geometry in
            Edges(
                before: geometry.contentOffset.x > 1,
                after: geometry.contentOffset.x + geometry.containerSize.width < geometry
                    .contentSize.width - 1
            )
        } action: { _, edges in
            more = edges
        }
        .clipShape(.capsule)
        .glassCapsule()
        .mask {
            HStack(spacing: 0) {
                LinearGradient(colors: [.clear, .black], startPoint: .leading, endPoint: .trailing)
                    .frame(width: more.before ? Metrics.Keys.fade : 0)
                Rectangle()
                LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing)
                    .frame(width: more.after ? Metrics.Keys.fade : 0)
            }
        }
    }

    /// Whether `key` is a modifier held for the next key.
    private func held(_ key: AccessoryKey) -> Bool {
        guard let holds = key.holds else { return false }
        return input.held.contains(holds)
    }

    /// Whether there are keys beyond each edge.
    struct Edges: Equatable {
        let before: Bool
        let after: Bool
    }
}
