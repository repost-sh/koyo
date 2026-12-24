import Foundation
import SwiftUI
import Testing

@testable import KoyoKit
@testable import KoyoWire

/// An agent's markdown read into the blocks the chat sets as GitHub does: headings by level,
/// paragraphs, lists of each kind at their depths, each starting apart from the one before it,
/// an item's later paragraphs under its first, task boxes ticked or not, quotes of blocks, code
/// with its language, tables by column with how each lines up, rules; and a picture made a link
/// to itself.
struct MarkdownTests {
    @Test func aDocumentReadsIntoItsBlocksInOrder() {
        let text = """
            # Keeping the last line

            The **last line** went missing, as `lines()` read it.

            ## What changed

            - takes off one newline
              - a Windows ending stays
            - a test keeps it

            1. Read it
            2. Fixed it

            - [x] Keep it
            - [ ] Note it

            > A newline ends a line.
            >
            > - it starts none

            ```rust
            pub fn lines() {}
            ```

            ---

            After the rule.
            """
        #expect(
            MarkdownBlock.blocks(of: text).map(shape) == [
                "h1 Keeping the last line",
                "p The last line went missing, as lines() read it.",
                "h2 What changed",
                "• takes off one newline",
                "  • a Windows ending stays",
                "• a test keeps it",
                "1. Read it",
                "2. Fixed it",
                "[x] Keep it",
                "[ ] Note it",
                "> p A newline ends a line. | • it starts none",
                "code pub fn lines() {}",
                "---",
                "p After the rule.",
            ]
        )
    }

    @Test func anItemsLaterParagraphGoesUnderItsFirstWithoutAMark() {
        let text = "- first\n\n  more of the first\n- second\n"
        #expect(
            MarkdownBlock.blocks(of: text).map(shape) == [
                "• first", "  more of the first", "• second",
            ]
        )
    }

    @Test func aListStartsWhereNoListWasBeforeIt() {
        let text = "- one\n  - under one\n- two\n\n1. first\n\nBetween.\n\n- again\n"
        let starts = MarkdownBlock.blocks(of: text).map { block -> Bool? in
            if case .item(_, _, let starts, _) = block { starts } else { nil }
        }
        #expect(starts == [true, false, false, true, nil, true])
    }

    @Test func aTableReadsByColumnWithHowEachLinesUp() throws {
        let text = """
            | Test | Before | After |
            |:-----|:------:|------:|
            | `kept` | failed | passed |
            | empty | | passed |
            """
        let blocks = MarkdownBlock.blocks(of: text)
        guard case .table(let table) = try #require(blocks.first) else {
            Issue.record("not a table: \(blocks)")
            return
        }
        #expect(table.columns == [.leading, .center, .trailing])
        #expect(table.head.map(plain) == ["Test", "Before", "After"])
        #expect(
            table.rows.map { $0.map(plain) } == [
                ["kept", "failed", "passed"], ["empty", "", "passed"],
            ]
        )
    }

    @MainActor
    @Test func aPictureIsALinkToItself() throws {
        let blocks = MarkdownBlock.blocks(of: "See ![the run](https://example.com/run.png) here.")
        guard case .paragraph(let words) = try #require(blocks.first) else {
            Issue.record("not a paragraph: \(blocks)")
            return
        }
        let block = MarkdownBlockView(block: .paragraph(words), em: 16, quoted: false, tail: nil)
        let styled = block.styled(words)
        let links = styled.runs.compactMap(\.link)
        #expect(links == [URL(string: "https://example.com/run.png")])
    }

    /// An answer's image, and a line that's only a link to it, aren't said beside the picture; words
    /// about it are, and so is what stands for no picture that shows.
    @Test func whatOnlyStandsForAPictureThatShowsIsLeftOut() throws {
        let json = """
            [{"file": "1.png", "name": "a lake.png", "mime": "image/png",
              "sources": ["shots/a%20lake.png", "/tmp/a%20lake.png"]}]
            """
        let pictures = try JSONDecoder().decode([KoyoWire.Attachment].self, from: Data(json.utf8))
        let text = """
            Here it is: ![A lake](/tmp/a%20lake.png)

            ![A lake](/tmp/a%20lake.png)

            - [a lake.png](/tmp/a%20lake.png)
            - [a lake.png](/tmp/a%20lake.png) is ready
            - [lake.svg](/tmp/lake.svg)

            ![Another](/tmp/another.png)
            """
        let blocks = MarkdownBlock.blocks(of: text)
        let left: [MarkdownBlock] = blocks.without(ShownPictures(pictures))
        let says: [String] = left.map { shape($0) }
        #expect(
            says == ["p Here it is: ", "• a lake.png is ready", "• lake.svg", "p Another"]
        )
        let whole: [MarkdownBlock] = blocks.without(ShownPictures())
        #expect(whole == blocks)
    }

    /// `block` as a line to compare: its kind, its depth where it has one, and its words.
    private func shape(_ block: MarkdownBlock) -> String {
        switch block {
        case .paragraph(let words): "p \(plain(words))"
        case .heading(let level, let words): "h\(level) \(plain(words))"
        case .item(let mark, let depth, _, let words):
            String(repeating: "  ", count: depth - 1) + marked(mark) + plain(words)
        case .quote(let inner): "> " + inner.map(shape).joined(separator: " | ")
        case .code(let code): "code \(code)"
        case .table: "table"
        case .rule: "---"
        }
    }

    private func marked(_ mark: MarkdownMark?) -> String {
        switch mark {
        case .bullet: "• "
        case .number(let ordinal): "\(ordinal). "
        case .task(let done): done ? "[x] " : "[ ] "
        case nil: "  "
        }
    }

    private func plain(_ words: AttributedString) -> String {
        String(words.characters)
    }
}
