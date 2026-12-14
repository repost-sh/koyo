import SwiftUI

/// A block of an agent's markdown, as the chat typesets it: a paragraph, a heading, an item of
/// a list, a quote of blocks, a block of code, a table, or a rule; each with its words, inline
/// styles kept.
indirect enum MarkdownBlock: Hashable {
    case paragraph(AttributedString)
    case heading(level: Int, AttributedString)
    /// An item of a list, `depth` lists in, with its mark; nil for a paragraph of an item after
    /// its first, which goes under the first's words. It `starts` a list in no other, which
    /// stands as far from what's before it as a paragraph does.
    case item(MarkdownMark?, depth: Int, starts: Bool, AttributedString)
    case quote([MarkdownBlock])
    case code(language: String?, String)
    case table(MarkdownTable)
    case rule

    /// The blocks of `text`, markdown, in order; text that doesn't read as markdown is one
    /// paragraph of itself.
    static func blocks(of text: String) -> [MarkdownBlock] {
        let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .full)
        guard let parsed = try? AttributedString(markdown: text, options: options) else {
            return [.paragraph(AttributedString(text))]
        }
        var leaves: [MarkdownLeaf] = []
        for run in parsed.runs {
            let words = AttributedString(parsed[run.range])
            if let last = leaves.last, last.intent == run.presentationIntent {
                leaves[leaves.count - 1].words.append(words)
            } else {
                leaves.append(MarkdownLeaf(intent: run.presentationIntent, words: words))
            }
        }
        return blocks(of: leaves.map { ($0.path, $0.words) })
    }

    /// The blocks `leaves` make, each the blocks it's in from the outermost and its words: a
    /// quote's together in one, a table's cells together in one, each other one a block of its
    /// own.
    private static func blocks(
        of leaves: [([PresentationIntent.IntentType], AttributedString)]
    ) -> [MarkdownBlock] {
        var blocks: [MarkdownBlock] = []
        var place = ListPlace()
        var at = 0
        while at < leaves.count {
            let (path, words) = leaves[at]
            let outer = path.first
            let together = leaves[at...].prefix { $0.0.first == outer }
            switch outer?.kind {
            case .blockQuote?:
                let quoted = together.map { (Array($0.0.dropFirst()), $0.1) }
                blocks.append(.quote(self.blocks(of: quoted)))
                at += together.count
                place = ListPlace()
            case .table(let columns)?:
                blocks.append(.table(MarkdownTable(columns: columns, cells: Array(together))))
                at += together.count
                place = ListPlace()
            default:
                blocks.append(block(of: path, words, after: &place))
                at += 1
            }
        }
        return blocks
    }

    /// The block of a paragraph, a heading, a block of code or a rule in `path`, the blocks it's
    /// in from the outermost, saying `words`; `place` where in a list the block before was: a
    /// later paragraph of the same item goes under it without a mark of its own, and an item of
    /// another list than the one before starts one.
    private static func block(
        of path: [PresentationIntent.IntentType],
        _ words: AttributedString,
        after place: inout ListPlace
    ) -> MarkdownBlock {
        let inner = Array(path.reversed())
        let before = place
        place = ListPlace(
            item: inner.first(where: \.isItem)?.identity,
            list: path.first(where: \.isList)?.identity
        )
        for intent in inner {
            switch intent.kind {
            case .codeBlock(let language):
                return .code(
                    language: language,
                    String(words.characters).trimmingCharacters(in: .newlines)
                )
            case .header(let level):
                return .heading(level: level, words)
            case .thematicBreak:
                return .rule
            default:
                continue
            }
        }
        guard let item = place.item else { return .paragraph(words) }
        let depth = inner.count(where: \.isItem)
        guard item != before.item else {
            return .item(nil, depth: depth, starts: false, words)
        }
        let starts = place.list != before.list
        return MarkdownMark.of(inner, words)
            .map { .item($0.mark, depth: depth, starts: starts, $0.words) } ?? .paragraph(words)
    }
}

/// Where in a list a block is: the item it's in, and the list in no other it's in, by their
/// identities; none of either for a block in no list.
private struct ListPlace {
    var item: Int?
    var list: Int?
}

/// What marks an item of a list: a bullet, its number in an ordered list, or a box, ticked when
/// the task is done.
enum MarkdownMark: Hashable {
    case bullet
    case number(Int)
    case task(done: Bool)

    /// The mark of the item innermost in `inner`, the blocks a block is in from the innermost,
    /// and its words without a task's box, as GitHub reads `[ ]` and `[x]` starting an item.
    static func of(
        _ inner: [PresentationIntent.IntentType],
        _ words: AttributedString
    ) -> (mark: MarkdownMark, words: AttributedString)? {
        guard let place = inner.firstIndex(where: \.isItem),
            case .listItem(let ordinal) = inner[place].kind
        else { return nil }
        let text = String(words.characters)
        for (box, done) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)]
        where text.hasPrefix(box) {
            let rest = words.characters.index(words.startIndex, offsetBy: box.count)
            return (.task(done: done), AttributedString(words[rest...]))
        }
        let list = inner.dropFirst(place + 1).first?.kind
        if case .orderedList? = list { return (.number(ordinal), words) }
        return (.bullet, words)
    }
}

/// A table of an agent's markdown: how each column lines up, its head, and its rows, every row
/// a cell for each column.
struct MarkdownTable: Hashable {
    enum Alignment: Hashable {
        case leading, center, trailing
    }

    let columns: [Alignment]
    let head: [AttributedString]
    let rows: [[AttributedString]]

    /// The table of `columns` whose cells are `cells`, each the blocks it's in from the outermost
    /// and its words; a cell left empty has no words.
    init(
        columns: [PresentationIntent.TableColumn],
        cells: [([PresentationIntent.IntentType], AttributedString)]
    ) {
        self.columns = columns.map { column in
            switch column.alignment {
            case .center: .center
            case .right: .trailing
            default: .leading
            }
        }
        let empty = [AttributedString](repeating: AttributedString(), count: columns.count)
        var head = empty
        var rows: [Int: [AttributedString]] = [:]
        for (path, words) in cells {
            var column: Int?
            var row: Int?
            for intent in path {
                switch intent.kind {
                case .tableCell(let at): column = at
                case .tableRow(let at): row = at
                default: break
                }
            }
            guard let column, column < columns.count else { continue }
            if let row {
                rows[row, default: empty][column] = words
            } else {
                head[column] = words
            }
        }
        self.head = head
        self.rows = rows.keys.sorted().compactMap { rows[$0] }
    }
}

/// The words one intent holds, as the parser hands them on: a paragraph, a heading, a cell, a
/// block of code or a rule.
private struct MarkdownLeaf {
    let intent: PresentationIntent?
    var words: AttributedString

    /// The blocks it's in, from the outermost.
    var path: [PresentationIntent.IntentType] { (intent?.components ?? []).reversed() }
}

extension PresentationIntent.IntentType {
    /// Whether it's an item of a list.
    fileprivate var isItem: Bool {
        if case .listItem = kind { true } else { false }
    }

    /// Whether it's a list, ordered or not.
    fileprivate var isList: Bool {
        switch kind {
        case .orderedList, .unorderedList: true
        default: false
        }
    }
}
