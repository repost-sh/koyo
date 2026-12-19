import SwiftUI

/// A row of the host and worktree popovers, at the host popover's measures: its glyph in a column
/// of its own, its title, then, for a row that picks, a check while it's the one picked.
struct PopoverRow<Glyph: View, Title: View>: View {
    let glyph: Glyph
    let title: Title
    /// Whether it's the one picked, for a row that picks one; nil for a row that does something.
    var picked: Bool?

    var body: some View {
        HStack(spacing: Metrics.Popover.gap) {
            glyph
                .frame(width: Metrics.Popover.glyphWidth, alignment: .leading)
            title
            Spacer(minLength: picked == nil ? 0 : 12)
            if picked == true {
                Image(systemName: "checkmark")
                    .font(Metrics.Popover.check)
                    .accessibilityHidden(true)
            }
        }
        .frame(height: Metrics.Popover.row)
        .contentShape(.rect)
    }
}

/// A popover row's symbol, which says nothing aloud: its title does.
struct PopoverGlyph: View {
    let symbol: String

    var body: some View {
        Image(systemName: symbol)
            .font(Metrics.Popover.glyph)
            .accessibilityHidden(true)
    }
}

extension View {
    /// Laid out as the host and worktree popovers' rows are, at the host popover's measures.
    func popoverList() -> some View {
        font(Metrics.Popover.font)
            .buttonStyle(.plain)
            .padding(.leading, Metrics.Popover.leading)
            .padding(.trailing, Metrics.Popover.trailing)
            .padding(.vertical, 8)
            .frame(width: Metrics.Popover.width)
    }
}
