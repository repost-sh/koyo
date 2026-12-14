import SwiftUI

/// An agent's markdown, typeset: headings larger and bold, lists with their bullets or numbers
/// and depth, quotes behind a bar, inline code in a mono face on a faint ground, and blocks of
/// code in a mono face on a dark card that scrolls sideways.
struct MarkdownView: View {
    let text: String

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(Array(MarkdownBlock.blocks(of: text).enumerated()), id: \.offset) { _, block in
                view(of: block)
            }
        }
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func view(of block: MarkdownBlock) -> some View {
        switch block {
        case .paragraph(let words):
            Text(styled(words))
        case .heading(let level, let words):
            Text(styled(words))
                .font(level == 1 ? .title2.bold() : level == 2 ? .title3.bold() : .headline)
                .padding(.top, 4)
        case .item(let ordinal, let depth, let words):
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(ordinal.map { "\($0)." } ?? "•")
                    .foregroundStyle(Palette.muted)
                    .monospacedDigit()
                Text(styled(words))
            }
            .padding(.leading, CGFloat(depth - 1) * 18)
        case .quote(let words):
            Text(styled(words))
                .foregroundStyle(Palette.muted)
                .padding(.leading, 12)
                .overlay(alignment: .leading) {
                    Capsule().fill(Palette.hairline).frame(width: 3)
                }
        case .code(_, let code):
            ScrollView(.horizontal) {
                Text(code)
                    .font(.callout.monospaced())
                    .padding(12)
            }
            .scrollIndicators(.hidden)
            .codeCard(cornerRadius: 12, edged: true)
        case .rule:
            Rectangle().fill(Palette.hairline).frame(height: 1)
        }
    }

    /// `words` with its inline code set in a mono face on a faint ground.
    private func styled(_ words: AttributedString) -> AttributedString {
        var styled = words
        for run in styled.runs where run.inlinePresentationIntent?.contains(.code) == true {
            styled[run.range].font = .callout.monospaced()
            styled[run.range].backgroundColor = Palette.hairline.opacity(0.45)
        }
        return styled
    }
}
