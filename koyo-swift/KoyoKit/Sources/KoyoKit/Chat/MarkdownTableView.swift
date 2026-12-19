import SwiftUI

/// A table of an agent's markdown as GitHub sets it (`Primer`): as wide as its words, scrolling
/// sideways past the screen's; its head bold, each cell lined and padded, lined up as its column
/// says, and every other row of its body washed.
struct MarkdownTableView: View {
    @Environment(\.palette) private var palette
    let table: MarkdownTable
    /// How big its words are.
    let em: CGFloat
    /// A cell's words, styled as the paragraphs around the table are.
    let styled: (AttributedString) -> AttributedString

    var body: some View {
        ScrollView(.horizontal) {
            Grid(horizontalSpacing: 0, verticalSpacing: 0) {
                GridRow {
                    ForEach(Array(table.head.enumerated()), id: \.offset) { column, words in
                        cell(words, column: column, head: true, washed: false)
                    }
                }
                ForEach(Array(table.rows.enumerated()), id: \.offset) { row, cells in
                    GridRow {
                        ForEach(Array(cells.enumerated()), id: \.offset) { column, words in
                            cell(words, column: column, head: false, washed: row % 2 == 1)
                        }
                    }
                }
            }
            .overlay {
                Rectangle().strokeBorder(palette.washLine, lineWidth: 0.5)
            }
        }
        .scrollIndicators(.hidden)
        .fixedSize(horizontal: false, vertical: true)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// A cell saying `words` in `column`: bold in the `head`, on the wash in a `washed` row,
    /// lined on every side, half the line its own and half its neighbour's.
    private func cell(
        _ words: AttributedString,
        column: Int,
        head: Bool,
        washed: Bool
    ) -> some View {
        let alignment = table.columns.indices.contains(column) ? table.columns[column] : .leading
        return MarkdownWords.text(styled(words))
            .textRenderer(MarkdownRenderer(em: em, palette: palette))
            .font(.system(size: em, weight: head ? .semibold : .regular))
            .multilineTextAlignment(alignment.text)
            .padding(Primer.cell)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: alignment.frame)
            .background(washed ? palette.codeWash : palette.chat)
            .overlay {
                Rectangle().strokeBorder(palette.washLine, lineWidth: 0.5)
            }
    }
}

extension MarkdownTable.Alignment {
    /// How a cell's lines line up.
    fileprivate var text: TextAlignment {
        switch self {
        case .leading: .leading
        case .center: .center
        case .trailing: .trailing
        }
    }

    /// Where a cell's words sit in it.
    fileprivate var frame: Alignment {
        switch self {
        case .leading: .leading
        case .center: .center
        case .trailing: .trailing
        }
    }
}
