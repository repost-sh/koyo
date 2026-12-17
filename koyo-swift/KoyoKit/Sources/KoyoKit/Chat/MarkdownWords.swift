import SwiftUI

/// The words of a block of an agent's markdown as one text, as `MarkdownRenderer` draws it: each
/// stretch of code inline marked (`InlineCode`), the piece with its last letter as its end; and,
/// while an answer is revealed, each stretch revealed lately marked with when it was (`FadeIn`,
/// `TailFade`).
enum MarkdownWords {
    /// `words` as one text, its code inline marked, and what `fading` says came lately.
    static func text(_ words: AttributedString, fading: TailFade? = nil) -> Text {
        let steps = fading?.steps ?? []
        if steps.isEmpty {
            return staticText(words)
        }
        let codes = spans(in: words)
        let at = Array(words.characters.indices) + [words.endIndex]
        let count = at.count - 1
        var cuts: Set<Int> = [0, count]
        for code in codes {
            cuts.formUnion([code.lowerBound, code.upperBound - 1, code.upperBound])
        }
        for step in steps {
            cuts.formUnion([min(step.from, count), min(step.upTo, count)])
        }
        let ends = cuts.sorted()
        var text = Text(verbatim: "")
        for (lower, upper) in zip(ends, ends.dropFirst()) where lower < upper {
            var piece = Text(AttributedString(words[at[lower]..<at[upper]]))
            if let code = codes.first(where: { $0.contains(lower) }) {
                piece = piece.customAttribute(InlineCode(ends: upper == code.upperBound))
            }
            if let step = steps.first(where: { $0.from <= lower && lower < $0.upTo }) {
                piece = piece.customAttribute(FadeIn(at: step.at))
            }
            text = Text("\(text)\(piece)")
        }
        return text
    }

    /// Single-pass O(runs) builder for static blocks without reveal animation, avoiding character
    /// index array allocations and double-pass run scanning.
    private static func staticText(_ words: AttributedString) -> Text {
        var built: Text?
        for (intent, range) in words.runs[\.inlinePresentationIntent] where !range.isEmpty {
            if (intent ?? []).contains(.code) {
                if built == nil, words.startIndex < range.lowerBound {
                    built = Text(AttributedString(words[words.startIndex..<range.lowerBound]))
                }
                let last = words.characters.index(before: range.upperBound)
                if range.lowerBound < last {
                    let body = Text(AttributedString(words[range.lowerBound..<last]))
                        .customAttribute(InlineCode(ends: false))
                    built = built.map { Text("\($0)\(body)") } ?? body
                }
                let tail = Text(AttributedString(words[last..<range.upperBound]))
                    .customAttribute(InlineCode(ends: true))
                built = built.map { Text("\($0)\(tail)") } ?? tail
            } else if let current = built {
                let plain = Text(AttributedString(words[range]))
                built = Text("\(current)\(plain)")
            }
        }
        return built ?? Text(words)
    }

    /// The stretches of `words` that are code inline, by the places of their letters, none empty.
    private static func spans(in words: AttributedString) -> [Range<Int>] {
        let letters = words.characters
        var cursor = letters.startIndex
        var offset = 0
        var ranges: [Range<Int>] = []
        for (intent, range) in words.runs[\.inlinePresentationIntent] where !range.isEmpty {
            let lower = offset + letters.distance(from: cursor, to: range.lowerBound)
            let upper = lower + letters.distance(from: range.lowerBound, to: range.upperBound)
            cursor = range.upperBound
            offset = upper
            if (intent ?? []).contains(.code) {
                ranges.append(lower..<upper)
            }
        }
        return ranges
    }
}
