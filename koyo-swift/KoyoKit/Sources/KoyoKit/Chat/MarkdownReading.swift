import Foundation
import QuartzCore

/// An agent's markdown read as it streams in (`MarkdownView`): the text grows at its end, so what
/// is finished is read once, into sections kept as they are, and only what comes after them is
/// read again as more comes. The sections hold the blocks a reading of the whole text holds, in
/// order.
///
/// A section ends where a block starts after a blank line on a line that begins with a letter,
/// a heading's `#`, a fence's backtick, a quote's `>` or a table's `|`, with no block before it
/// reaching that line: CommonMark reads blocks line by line, and such a line begins no item of a
/// list and goes on with nothing before the blank line, however it goes on, so the blocks before
/// it are closed for good. A link's definition counts wherever it is, so a text that has one is
/// read whole each time.
///
/// It also tells, while an answer is revealed word by word, when each word of the last block that
/// came lately shows (`fresh`), the block's words read last time and their steps kept for it.
final class MarkdownReading {
    /// The text last read into sections, and the sections produced for it, reused while unchanged.
    private var lastText: String?
    private var lastSections: [MarkdownSection] = []
    /// The sections read and kept, which nothing the text grows by can change.
    private var kept: [MarkdownSection] = []
    /// The text the kept sections were read from, which the text starts with while it grows.
    private var read = ""
    /// The words of the last block read last time, how many letters they are, the steps they
    /// grew by lately, word by word, and where the word the stream cut short starts, while it
    /// waits.
    private var tail = ""
    private var letters = 0
    private var steps: [TailFade.Step] = []
    private var cut: Int?

    /// The sections of `text`: those kept as long as `text` starts with what they were read from,
    /// and what follows them read now, its finished blocks kept for next time.
    func sections(of text: String) -> [MarkdownSection] {
        if lastText == text { return lastSections }
        let keptMatches = !read.isEmpty && text.utf8.starts(with: read.utf8)
        let suffixStart =
            keptMatches
            ? text.utf8.index(text.startIndex, offsetBy: read.utf8.count) : text.startIndex
        let links = Self.definesLinks(
            in: text[suffixStart...],
            precededByBracket: keptMatches && read.utf8.last == UInt8(ascii: "]")
        )
        let rest: String
        if links || !keptMatches {
            kept = []
            read = ""
            rest = text
        } else {
            rest = String(text[suffixStart...])
        }
        let result = parseSections(of: rest, links: links)
        lastText = text
        lastSections = result
        return result
    }

    private func parseSections(of rest: String, links: Bool) -> [MarkdownSection] {
        guard let leaves = MarkdownLeaf.leaves(of: rest) else {
            return kept + [section([.paragraph(AttributedString(rest))])]
        }
        var open = leaves[...]
        if !links {
            let cuts = Self.cuts(of: leaves, in: rest)
            if let last = cuts.last {
                var previous = 0
                for cut in cuts {
                    kept.append(section(MarkdownBlock.blocks(of: leaves[previous..<cut.leaf])))
                    previous = cut.leaf
                }
                read += rest[..<rest.utf8.index(rest.startIndex, offsetBy: last.offset)]
                open = leaves[previous...]
            }
        }
        let blocks = MarkdownBlock.blocks(of: open)
        return blocks.isEmpty ? kept : kept + [section(blocks)]
    }

    /// When the words of `block`, the last block of the text read last, that came lately show:
    /// nil unless `reveal` reveals the answer. Read each time the text is, revealed or not, so a
    /// reveal starts from what showed. Each word the block's words grew by at their end since
    /// they were read last is a step that shows when `reveal` gives it to; the words of a block
    /// other than the last one read, or whose words changed other than at their end, all came
    /// then. A word the stream cut short, at the end while the answer streams, waits for the rest
    /// of it, and shows once the lag passes if none comes; with more of it, it's given its time
    /// again with the rest, unless it showed already. A step a fade ago has faded in and is let
    /// go.
    @MainActor
    func fresh(_ block: MarkdownBlock?, reveal: AnswerReveal?) -> TailFade? {
        let words = block?.growing ?? ""
        let count = words.count
        defer {
            tail = words
            letters = count
        }
        guard let reveal else {
            steps = []
            cut = nil
            return nil
        }
        let now = CACurrentMediaTime()
        var from = letters
        if !words.hasPrefix(tail) {
            steps = []
            cut = nil
            from = 0
        } else if count > letters, let waiting = cut, let step = steps.last, step.at > now {
            steps.removeLast()
            from = waiting
        }
        if count > from {
            let start =
                from <= count - from
                ? words.index(words.startIndex, offsetBy: from)
                : words.index(words.endIndex, offsetBy: from - count)
            let trailing = Self.words(of: words[start...], offset: from)
            give(
                trailing,
                cutShort: reveal.streams && words.last?.isWhitespace == false,
                times: reveal
            )
        }
        steps.removeAll { $0.at <= now - Metrics.Chat.fadeIn }
        return TailFade(steps: steps)
    }

    /// Gives each of `words`, by the places of their letters, the time `reveal` shows it at; the
    /// last, `cutShort`, the time it shows at if no more of it comes.
    @MainActor
    private func give(_ words: [Range<Int>], cutShort: Bool, times reveal: AnswerReveal) {
        let paced = cutShort ? words.dropLast() : words[...]
        for (word, at) in zip(paced, reveal.times(for: paced.map(\.count))) {
            steps.append(TailFade.Step(from: word.lowerBound, upTo: word.upperBound, at: at))
        }
        cut = nil
        if cutShort, let last = words.last {
            steps.append(
                TailFade.Step(from: last.lowerBound, upTo: last.upperBound, at: reveal.held())
            )
            cut = last.lowerBound
        }
    }

    /// The words of `characters`, numbered from `offset`: each with the spaces after it.
    static func words<S: Collection>(of characters: S, offset: Int = 0) -> [Range<Int>]
    where S.Element == Character {
        var words: [Range<Int>] = []
        var start = offset
        var position = offset
        var previousWhitespace = false
        for character in characters {
            let whitespace = character.isWhitespace
            if position > start, !whitespace, previousWhitespace {
                words.append(start..<position)
                start = position
            }
            previousWhitespace = whitespace
            position += 1
        }
        if start < position { words.append(start..<position) }
        return words
    }

    /// `blocks` as the section after those kept.
    private func section(_ blocks: [MarkdownBlock]) -> MarkdownSection {
        MarkdownSection(id: kept.count, blocks: blocks, before: kept.last?.blocks.last)
    }

    /// Every finished section boundary of `text`, read as `leaves`: each pair names the first leaf
    /// after a finished section and the UTF-8 offset in `text` of the line that leaf starts on.
    private static func cuts(
        of leaves: [MarkdownLeaf],
        in text: String
    ) -> [(
        leaf: Int, offset: Int
    )] {
        let bytes = Array(text.utf8)
        let starts = lineStarts(of: bytes)
        var reached = 0
        var found: [(leaf: Int, offset: Int)] = []
        for (at, leaf) in leaves.enumerated() {
            defer { reached = max(reached, leaf.lines?.upperBound ?? reached) }
            guard at > 0, let line = leaf.lines?.lowerBound, line >= 2, line <= starts.count,
                reached < line,
                leaf.path.first?.identity != leaves[at - 1].path.first?.identity,
                isBlank(bytes[starts[line - 2]..<starts[line - 1]]),
                startsAlone(bytes[starts[line - 1]...].first)
            else { continue }
            found.append((leaf: at, offset: starts[line - 1]))
        }
        return found
    }

    /// The UTF-8 offset each line of `bytes` starts at, the first line's first; a line ends at a
    /// line feed, a carriage return, or both, as CommonMark ends one.
    private static func lineStarts(of bytes: [UInt8]) -> [Int] {
        var starts = [0]
        var at = 0
        while at < bytes.count {
            switch bytes[at] {
            case UInt8(ascii: "\r")
            where at + 1 < bytes.count && bytes[at + 1] == UInt8(ascii: "\n"):
                at += 2
                starts.append(at)
            case UInt8(ascii: "\r"), UInt8(ascii: "\n"):
                at += 1
                starts.append(at)
            default:
                at += 1
            }
        }
        return starts
    }

    /// Whether `line` holds nothing but spaces, tabs and its ending.
    private static func isBlank(_ line: ArraySlice<UInt8>) -> Bool {
        line.allSatisfy { Self.blank.contains($0) }
    }

    /// What a blank line may hold: spaces, tabs and its ending.
    private static let blank: Set<UInt8> = [
        UInt8(ascii: " "), UInt8(ascii: "\t"), UInt8(ascii: "\r"), UInt8(ascii: "\n"),
    ]

    /// Whether a line beginning with `first` begins a block that goes on with nothing before it,
    /// however the line goes on: a letter, any character past ASCII, a heading's `#`, a fence's
    /// backtick, a quote's `>` or a table's `|`; not a space, a digit or a list's mark.
    private static func startsAlone(_ first: UInt8?) -> Bool {
        guard let first else { return false }
        return first >= 0x80 || (UInt8(ascii: "a")...UInt8(ascii: "z")).contains(first | 0x20)
            || [UInt8(ascii: "#"), UInt8(ascii: "`"), UInt8(ascii: ">"), UInt8(ascii: "|")]
                .contains(first)
    }

    /// Whether `text` may define a link, `[name]: destination`, which counts wherever it is;
    /// `precededByBracket` carries a trailing `]` from an already-checked prefix.
    private static func definesLinks(in text: Substring, precededByBracket: Bool) -> Bool {
        var after = precededByBracket
        for byte in text.utf8 {
            if after && byte == UInt8(ascii: ":") { return true }
            after = byte == UInt8(ascii: "]")
        }
        return false
    }
}

/// Blocks of an agent's markdown read together (`MarkdownReading`), and the block before them,
/// which sets the room over the first. A section kept is the same one each time the text is read,
/// so a view of it is drawn once however much the text grows after it.
final class MarkdownSection: Identifiable, Sendable {
    let id: Int
    let blocks: [MarkdownBlock]
    let before: MarkdownBlock?

    init(id: Int, blocks: [MarkdownBlock], before: MarkdownBlock?) {
        self.id = id
        self.blocks = blocks
        self.before = before
    }
}
