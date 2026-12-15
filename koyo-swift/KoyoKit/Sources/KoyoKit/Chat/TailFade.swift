import QuartzCore

/// What of the block an answer is revealed into came in lately (`MarkdownReading.fresh`): each
/// step of it, a word of the block by the places of its letters, and when on the display's clock
/// it shows, which it fades in from (`MarkdownWords`, `MarkdownRenderer`).
struct TailFade: Equatable {
    let steps: [Step]

    struct Step: Equatable {
        let from: Int
        let upTo: Int
        let at: CFTimeInterval
    }
}

extension MarkdownBlock {
    /// The words it says last, which grow as an answer streams into it: a paragraph's, a
    /// heading's, an item's, a block of code's, or its last block's for a quote; none for a
    /// table, whose cells come one by one, or a rule.
    var growing: String? {
        switch self {
        case .paragraph(let words), .heading(_, let words), .item(_, _, _, let words):
            String(words.characters)
        case .code(let code): code
        case .quote(let inner): inner.last?.growing
        case .table, .rule: nil
        }
    }
}
