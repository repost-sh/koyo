import Foundation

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
final class MarkdownReading {
    /// The sections read and kept, which nothing the text grows by can change.
    private var kept: [MarkdownSection] = []
    /// The text the kept sections were read from, which the text starts with while it grows.
    private var read = ""

    /// The sections of `text`: those kept as long as `text` starts with what they were read from,
    /// and what follows them read now, its finished blocks kept for next time.
    func sections(of text: String) -> [MarkdownSection] {
        let links = Self.definesLinks(text)
        if links || !text.utf8.starts(with: read.utf8) {
            kept = []
            read = ""
        }
        let start = text.utf8.index(text.startIndex, offsetBy: read.utf8.count)
        let rest = String(text[start...])
        guard let leaves = MarkdownLeaf.leaves(of: rest) else {
            return kept + [section([.paragraph(AttributedString(rest))])]
        }
        var open = leaves[...]
        if !links, let (cut, line) = Self.end(of: leaves, in: rest) {
            kept.append(section(MarkdownBlock.blocks(of: leaves[..<cut])))
            read += rest[..<rest.utf8.index(rest.startIndex, offsetBy: line)]
            open = leaves[cut...]
        }
        let blocks = MarkdownBlock.blocks(of: open)
        return blocks.isEmpty ? kept : kept + [section(blocks)]
    }

    /// `blocks` as the section after those kept.
    private func section(_ blocks: [MarkdownBlock]) -> MarkdownSection {
        MarkdownSection(id: kept.count, blocks: blocks, before: kept.last?.blocks.last)
    }

    /// Where the last finished section of `text`, read as `leaves`, ends: the first leaf after it,
    /// and the UTF-8 offset in `text` of the line that leaf starts on; nil when none ends in it.
    private static func end(of leaves: [MarkdownLeaf], in text: String) -> (Int, Int)? {
        let bytes = Array(text.utf8)
        let starts = lineStarts(of: bytes)
        var reached = 0
        var end: (Int, Int)?
        for (at, leaf) in leaves.enumerated() {
            defer { reached = max(reached, leaf.lines?.upperBound ?? reached) }
            guard at > 0, let line = leaf.lines?.lowerBound, line >= 2, line <= starts.count,
                reached < line,
                leaf.path.first?.identity != leaves[at - 1].path.first?.identity,
                isBlank(bytes[starts[line - 2]..<starts[line - 1]]),
                startsAlone(bytes[starts[line - 1]...].first)
            else { continue }
            end = (at, starts[line - 1])
        }
        return end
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

    /// Whether `text` may define a link, `[name]: destination`, which counts wherever it is.
    private static func definesLinks(_ text: String) -> Bool {
        var after = false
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
