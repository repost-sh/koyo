import SwiftUI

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
