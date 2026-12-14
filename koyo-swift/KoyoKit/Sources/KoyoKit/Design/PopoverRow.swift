import SwiftUI

/// A row of the host and worktree popovers, at the host popover's measures: its glyph in a column
/// of its own, its title, then, for a row that picks, a check while it's the one picked.
struct PopoverRow<Glyph: View, Title: View>: View {
    let glyph: Glyph
    let title: Title
    /// Whether it's the one picked, for a row that picks one; nil for a row that does something.
    var picked: Bool?

    var body: some View {
        HStack(spacing: Metrics.Overview.popoverGap) {
            glyph
                .frame(width: Metrics.Overview.popoverGlyphWidth, alignment: .leading)
            title
            Spacer(minLength: picked == nil ? 0 : 12)
            if picked == true {
                Image(systemName: "checkmark")
                    .font(Metrics.Overview.popoverCheck)
                    .accessibilityHidden(true)
            }
        }
        .frame(height: Metrics.Overview.popoverRow)
        .contentShape(.rect)
    }
}

/// A popover row's symbol, which says nothing aloud: its title does.
struct PopoverGlyph: View {
    let symbol: String

    var body: some View {
        Image(systemName: symbol)
            .font(Metrics.Overview.popoverGlyph)
            .accessibilityHidden(true)
    }
}

extension View {
    /// Laid out as the host and worktree popovers' rows are, at the host popover's measures.
    func popoverList() -> some View {
        font(Metrics.Overview.popoverFont)
            .buttonStyle(.plain)
            .padding(.leading, Metrics.Overview.popoverLeading)
            .padding(.trailing, Metrics.Overview.popoverTrailing)
            .padding(.vertical, 8)
            .frame(width: Metrics.Overview.popoverWidth)
    }
}
