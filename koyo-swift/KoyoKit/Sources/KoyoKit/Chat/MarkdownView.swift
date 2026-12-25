import SwiftUI

/// An agent's markdown, typeset as GitHub sets it (`Primer`), at a size that follows Dynamic
/// Type: headings in steps down from twice the text's size, the two largest over a line; lists
/// with their bullets, numbers or task boxes and their depth; quotes quieter behind a bar; code
/// inline in a mono face in a padded, rounded, lined box, and in blocks on a rounded, lined wash
/// that scrolls sideways, as tall as its lines (`MarkdownRenderer`); tables with a bold head,
/// their cells lined and every other row washed, scrolling sideways; links in the accent, a
/// picture as a link to it, and rules. Its words can be selected. It `fills` the width it's given,
/// as an answer does, or takes as little as its words need, as a message's bubble does. It's the
/// same view while its text is, so a chat's rows drawn again don't read their markdown again
/// (`equatable()`); and as its text streams in, what's finished is read and drawn once, in
/// sections, and only what follows them is read and drawn again (`MarkdownReading`). While an
/// answer `reveal`s it, the words of the last block that came lately are drawn as they show,
/// each fading in from its time (`TailWords`).
struct MarkdownView: View, Equatable {
    @Environment(\.palette) private var palette
    let text: String
    let fills: Bool
    let reveal: AnswerReveal?
    @ScaledMetric(relativeTo: .body) private var em: CGFloat = 16
    @State private var reading = MarkdownReading()

    init(text: String, fills: Bool = true, reveal: AnswerReveal? = nil) {
        self.text = text
        self.fills = fills
        self.reveal = reveal
    }

    nonisolated static func == (lhs: MarkdownView, rhs: MarkdownView) -> Bool {
        lhs.text == rhs.text && lhs.fills == rhs.fills && lhs.reveal === rhs.reveal
    }

    var body: some View {
        let sections =
            reveal == nil ? MarkdownCache.shared.sections(for: text) : reading.sections(of: text)
        let fade = reading.fresh(sections.last?.blocks.last, reveal: reveal)
        let tail = reveal.flatMap { clock in fade.map { TailWords(fade: $0, clock: clock) } }
        VStack(alignment: .leading, spacing: 0) {
            ForEach(sections) { section in
                MarkdownSectionView(
                    section: section,
                    em: em,
                    tail: section === sections.last ? tail : nil
                )
                .equatable()
            }
        }
        .textSelection(.enabled)
        .tint(palette.accent)
        .frame(maxWidth: fills ? .infinity : nil, alignment: .leading)
    }
}

/// A section of an agent's markdown (`MarkdownSection`), drawn again only when it's another: one
/// finished and kept is drawn once, however much of the text streams in after it; and the last,
/// as what was revealed lately of its last block, its `tail`, changes.
struct MarkdownSectionView: View, Equatable {
    let section: MarkdownSection
    let em: CGFloat
    let tail: TailWords?

    nonisolated static func == (lhs: MarkdownSectionView, rhs: MarkdownSectionView) -> Bool {
        lhs.section === rhs.section && lhs.em == rhs.em && lhs.tail == rhs.tail
    }

    var body: some View {
        MarkdownBlocks(
            blocks: section.blocks,
            em: em,
            quoted: false,
            after: section.before,
            tail: tail
        )
    }
}

/// `blocks` one under the other, with the room Primer leaves between them, in words `em` big:
/// `quoted`, in a quote's quieter words; the first as far from `after`, the block before them, as
/// Primer leaves it; the last's words revealed lately fading in, its `tail`; and without what only
/// stands for pictures the chat shows under them (`ShownPictures`).
struct MarkdownBlocks: View {
    @Environment(\.palette) private var palette
    @Environment(\.shownPictures) private var shown
    let blocks: [MarkdownBlock]
    let em: CGFloat
    let quoted: Bool
    var after: MarkdownBlock?
    var tail: TailWords?

    var body: some View {
        let blocks = blocks.without(shown)
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { at, block in
                MarkdownBlockView(
                    block: block,
                    em: em,
                    quoted: quoted,
                    tail: at == blocks.count - 1 ? tail : nil
                )
                .equatable()
                .padding(.top, room(over: at, in: blocks))
            }
        }
        .foregroundStyle(quoted ? palette.muted : palette.text)
    }

    /// The room over the block at `at`, after the one before it here, or `after` for the first.
    private func room(over at: Int, in blocks: [MarkdownBlock]) -> CGFloat {
        let before = at == 0 ? after : blocks[at - 1]
        return before.map { Self.room(over: blocks[at], after: $0) } ?? 0
    }

    /// The room over `block` after `before`, as Primer's margins leave it: little between the
    /// items of a list, more over a heading or a rule and under a rule, and a block's own
    /// otherwise, as over a list that starts after another.
    static func room(over block: MarkdownBlock, after before: MarkdownBlock) -> CGFloat {
        switch (before, block) {
        case (.item, .item(_, _, false, _)): Primer.itemRoom
        case (_, .heading), (_, .rule), (.rule, _): Primer.headingRoom
        default: Primer.blockRoom
        }
    }
}

/// A block of an agent's markdown in words `em` big, `quoted` in a quote's quieter words, its
/// words revealed lately fading in, its `tail`: drawn again only as it changes, so a block
/// finished above the one an answer is revealed into is laid out once.
struct MarkdownBlockView: View, Equatable {
    @Environment(\.palette) private var palette
    let block: MarkdownBlock
    let em: CGFloat
    let quoted: Bool
    let tail: TailWords?

    nonisolated static func == (lhs: MarkdownBlockView, rhs: MarkdownBlockView) -> Bool {
        lhs.block == rhs.block && lhs.em == rhs.em && lhs.quoted == rhs.quoted
            && lhs.tail == rhs.tail
    }

    var body: some View {
        switch block {
        case .paragraph(let words):
            paragraph(words)
        case .heading(let level, let words):
            heading(level, words)
        case .item(let mark, let depth, _, let words):
            item(mark, depth: depth, words)
        case .quote(let inner):
            AnyView(MarkdownBlocks(blocks: inner, em: em, quoted: true, tail: tail))
                .padding(.leading, em * 1.25)
                .padding(.trailing, em)
                .overlay(alignment: .leading) {
                    Rectangle().fill(palette.washLine).frame(width: em * 0.25)
                }
        case .code(let code):
            ScrollView(.horizontal) {
                words(AttributedString(code))
                    .font(.system(size: em * Primer.code, design: .monospaced))
                    .lineSpacing(em * Primer.code * 0.25)
                    .foregroundStyle(palette.text)
                    .padding(Primer.codePadding)
            }
            .scrollIndicators(.hidden)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                palette.codeWash,
                in: .rect(cornerRadius: Primer.corners, style: .continuous)
            )
            .overlay {
                RoundedRectangle(cornerRadius: Primer.corners, style: .continuous)
                    .strokeBorder(palette.washLine, lineWidth: Primer.codeLine)
            }
        case .table(let table):
            MarkdownTableView(table: table, em: em, styled: styled)
        case .rule:
            Rectangle().fill(palette.washLine).frame(height: em * 0.25)
        }
    }

    /// `text` drawn as an agent's markdown's words are (`MarkdownRenderer`), what `tail` says was
    /// revealed lately fading in.
    @ViewBuilder
    private func words(_ text: AttributedString) -> some View {
        if let tail {
            FadingWords(
                text: MarkdownWords.text(text, fading: tail.fade),
                em: em,
                clock: tail.clock
            )
        } else {
            MarkdownWords.text(text).textRenderer(MarkdownRenderer(em: em, palette: palette))
        }
    }

    /// A paragraph's words, at the text's size, its lines as far apart as Primer's.
    private func paragraph(_ words: AttributedString) -> some View {
        self.words(styled(words))
            .font(.system(size: em))
            .lineSpacing(em * Primer.leading)
    }

    /// A heading at `level`: bold and in steps down from twice the text's size, the smallest
    /// quieter, the two largest over a faint line.
    private func heading(_ level: Int, _ words: AttributedString) -> some View {
        self.words(styled(words))
            .font(.system(size: em * Primer.size(ofHeading: level), weight: .semibold))
            .foregroundStyle(level >= 6 || quoted ? palette.muted : palette.text)
            .padding(.bottom, level <= 2 ? em * Primer.size(ofHeading: level) * 0.3 : 0)
            .frame(maxWidth: .infinity, alignment: .leading)
            .overlay(alignment: .bottom) {
                if level <= 2 {
                    Rectangle().fill(palette.hairline).frame(height: 1)
                }
            }
            .accessibilityAddTraits(.isHeader)
    }

    /// An item of a list, `depth` lists in: its mark in the room the list leaves on the leading
    /// side, twice the text's size, then its words.
    private func item(_ mark: MarkdownMark?, depth: Int, _ words: AttributedString) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 0) {
            Group {
                switch mark {
                case .bullet:
                    Text(Self.bullets[(depth - 1) % Self.bullets.count])
                case .number(let ordinal):
                    Text("\(ordinal).").monospacedDigit()
                case .task(let done):
                    Image(systemName: done ? "checkmark.square.fill" : "square")
                        .foregroundStyle(done ? palette.accent : palette.muted)
                        .accessibilityLabel(done ? Words.done : Words.notDone)
                case nil:
                    Text(verbatim: "")
                }
            }
            .font(.system(size: em))
            .padding(.trailing, em * 0.4)
            .frame(width: em * 2, alignment: .trailing)
            paragraph(words)
        }
        .padding(.leading, CGFloat(depth - 1) * em * 2)
    }

    /// The bullets of a list, by its depth, as a browser draws them: a disc, a circle, a square.
    private static let bullets = ["•", "◦", "▪"]

    /// `words` with its inline code in a mono face, its last letter leaving after it the room its
    /// box takes on both sides (`kern`, `MarkdownRenderer`); struck words struck, links and
    /// pictures in the accent, underlined where the palette says so, a picture a link to it.
    func styled(_ words: AttributedString) -> AttributedString {
        var styled = words
        for run in words.runs {
            let inline = run.inlinePresentationIntent ?? []
            if inline.contains(.code) {
                styled[run.range].font = .system(size: em * Primer.code, design: .monospaced)
                if !run.range.isEmpty {
                    let last = styled.characters.index(before: run.range.upperBound)
                    styled[last..<run.range.upperBound].kern = 2 * em * Primer.codeRoom
                }
            }
            if inline.contains(.strikethrough) {
                styled[run.range].strikethroughStyle = .single
            }
            if let picture = run.imageURL {
                styled[run.range].link = picture
            }
            if run.link != nil || run.imageURL != nil {
                styled[run.range].foregroundColor = palette.accent
                if palette.underlinesLinks {
                    styled[run.range].underlineStyle = .single
                }
            }
        }
        return styled
    }
}
