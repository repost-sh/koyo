import SwiftUI

/// A block of an agent's markdown, as the chat typesets it: a paragraph, a heading, an item of
/// a list, a quote, a block of code, or a rule; each with its words, inline styles kept.
enum MarkdownBlock: Hashable {
    case paragraph(AttributedString)
    case heading(level: Int, AttributedString)
    /// An item of a list, `depth` lists in, with its number in an ordered list.
    case item(ordinal: Int?, depth: Int, AttributedString)
    case quote(AttributedString)
    case code(language: String?, String)
    case rule

    /// The blocks of `text`, markdown, in order; text that doesn't read as markdown is one
    /// paragraph of itself.
    static func blocks(of text: String) -> [MarkdownBlock] {
        let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .full)
        guard let parsed = try? AttributedString(markdown: text, options: options) else {
            return [.paragraph(AttributedString(text))]
        }
        var blocks: [MarkdownBlock] = []
        var intent: PresentationIntent?
        var words = AttributedString()
        func close() {
            guard !words.characters.isEmpty || intent?.isRule == true else { return }
            blocks.append(block(of: intent, words))
            words = AttributedString()
        }
        for run in parsed.runs {
            let runIntent = run.presentationIntent
            if runIntent != intent {
                close()
                intent = runIntent
            }
            words.append(parsed[run.range])
        }
        close()
        return blocks
    }

    private static func block(
        of intent: PresentationIntent?,
        _ words: AttributedString
    ) -> MarkdownBlock {
        let kinds = intent?.components.map(\.kind) ?? []
        var lists = 0
        var ordinal: Int?
        var ordered = false
        for kind in kinds {
            switch kind {
            case .codeBlock(let language):
                return .code(
                    language: language,
                    String(words.characters).trimmingCharacters(in: .newlines)
                )
            case .header(let level):
                return .heading(level: level, words)
            case .thematicBreak:
                return .rule
            case .listItem(let at) where ordinal == nil:
                ordinal = at
            case .orderedList:
                lists += 1
                if lists == 1 { ordered = true }
            case .unorderedList:
                lists += 1
            case .blockQuote:
                return .quote(words)
            default:
                break
            }
        }
        if let ordinal {
            return .item(ordinal: ordered ? ordinal : nil, depth: max(lists, 1), words)
        }
        return .paragraph(words)
    }
}

extension PresentationIntent {
    fileprivate var isRule: Bool {
        components.contains { if case .thematicBreak = $0.kind { true } else { false } }
    }
}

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
            .background(Palette.terminalCard, in: .rect(cornerRadius: 12, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(Palette.hairline.opacity(0.6), lineWidth: 0.5)
            }
            .environment(\.colorScheme, .dark)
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
