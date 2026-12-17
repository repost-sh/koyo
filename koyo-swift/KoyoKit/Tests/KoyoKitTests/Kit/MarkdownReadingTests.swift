import Foundation
import Testing

@testable import KoyoKit

/// An agent's markdown read as it streams in, a character at a time, holds at every step the
/// blocks a reading of all of it so far holds: through the places where a later line changes how
/// an earlier one reads, a link defined after it's used, a heading underlined, a list loose once
/// a blank line comes between its items, code and a comment with blank lines in them, a list's
/// item going on after one, quotes, lines ended as Windows ends them, and lines that start with
/// a list's mark. What's finished is read once and kept, and a text that isn't what was read
/// before is read anew.
struct MarkdownReadingTests {
    static let documents = [
        """
        # Keeping the last line

        The **last line** of a file went missing when no newline ended it, and an *empty* file \
        read as ~~one line~~ none. `lines()` now keeps it, as [the docs](https://example.com) say.

        ## What changed

        - `lines()` takes off one trailing newline, then splits
          - a Windows ending stays on its line
        - A test keeps the last line

        1. Read `src/lines.rs`
        2. Fixed the split

        - [x] Keep the last line
        - [ ] Note it in the changelog

        > A newline ends a line; it doesn't start the next one.

        ```rust
        pub fn lines(text: &str) -> Vec<&str> {

            text.split('\\n').collect()
        }
        ```

        | Test | Before | After |
        |:-----|:------:|------:|
        | `empty` | passed | passed |

        ---

        ![The test run](https://example.com/run.png)
        """,
        "See [the docs][docs] and [more].\n\nA paragraph between.\n\n[docs]: https://example.com\n"
            + "[more]: https://example.org\n\nAfter them.\n",
        "Title\n=====\n\nSome text.\n\nSub\n---\n\nAfter.\n",
        "- one\n- two\n\n- three\n\nAfter the list.\n\n1. a\n2. b\n\n3. c\n\nDone.\n",
        "Before.\n\n```\ncode\n\nmore code\n\nstill code\n```\n\nAfter.\n\n~~~\nTilde\n\nfence\n~~~\n",
        "Before.\n\n<!--\n\nhidden\n\n-->\n\nAfter.\n\n<div>\n\ninside\n\n</div>\n\nEnd.\n",
        "- item\n\n  continued\n\nPara\n\n    indented code\n\n    more\n\nEnd.\n",
        "> one\n>\n> two\n\n> three\nlazy\n\nOut.\n\n> - quoted item\n\nLast.\n",
        "First.\r\n\r\nSecond.\r\n\r\n# Head\r\n\r\nThird.\r\n",
        "*Emphasis* starts it.\n\n**Bold** too.\n\n_under_ too\n\n+ plus\n\nPlain.\n",
        "1. first\n   - nested\n\n   para in item\n2. second\n\nText after.\n\n10) tenth\n\nOver.\n",
        "| a | b |\n|---|---|\n| 1 | 2 |\n\nText.\n\n| c |\n|---|\n\nMore.\n",
        "Para\n\n---\n\nText\n\n***\n\n___\n\nEnd\n",
        "Ünïcode start.\n\n日本語の段落。\n\n😀 emoji start.\n\n#Not a heading\n\n#\n\nAfter.\n",
    ]

    @Test(arguments: documents)
    func streamedMarkdownReadsAsTheWholeAtEveryStep(_ document: String) {
        let reading = MarkdownReading()
        var text = ""
        for character in document {
            text.append(character)
            let streamed = reading.sections(of: text).flatMap(\.blocks)
            #expect(streamed == MarkdownBlock.blocks(of: text), "\(text.debugDescription)")
        }
    }

    @Test func whatsFinishedIsReadOnceAndKept() {
        let reading = MarkdownReading()
        let first = reading.sections(of: "Read once.\n\nThen more")
        let second = reading.sections(of: "Read once.\n\nThen more comes.\n\nAnd more.")
        #expect(first.count == 2 && second.count == 3)
        #expect(first.first === second.first)
        #expect(second.map(\.before) == [nil] + second.dropLast().map(\.blocks.last))
    }

    @Test func aTextThatIsntWhatWasReadIsReadAnew() {
        let reading = MarkdownReading()
        _ = reading.sections(of: "Read once.\n\nThen more.\n\nAnd more")
        let other = "Another text.\n\nWith *its* own words."
        #expect(reading.sections(of: other).flatMap(\.blocks) == MarkdownBlock.blocks(of: other))
    }

    @Test func aLoadedMultiParagraphDocumentSplitsIntoSeparateSections() {
        let reading = MarkdownReading()
        let essay = "First paragraph.\n\nSecond paragraph.\n\nThird paragraph.\n\nFourth paragraph."
        let sections = reading.sections(of: essay)
        #expect(sections.count == 4)
        #expect(sections.flatMap(\.blocks) == MarkdownBlock.blocks(of: essay))
    }

    @Test func unchangedTextReusesEveryCachedSectionInstance() {
        let reading = MarkdownReading()
        let text = "First paragraph.\n\nSecond paragraph still streaming"
        let first = reading.sections(of: text)
        let second = reading.sections(of: text)
        #expect(first.count == second.count)
        let reused = first.elementsEqual(second, by: ===)
        #expect(reused)
    }
}
