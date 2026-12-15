import SwiftUI

/// The words of a block of an agent's markdown as one text, as `MarkdownRenderer` draws it: each
/// stretch of code inline marked (`InlineCode`), the piece with its last letter as its end; and,
/// while an answer is revealed, each stretch revealed lately marked with when it was (`FadeIn`,
/// `TailFade`).
enum MarkdownWords {
    /// `words` as one text, its code inline marked, and what `fading` says came lately.
    static func text(_ words: AttributedString, fading: TailFade? = nil) -> Text {
        let codes = spans(in: words)
        let steps = fading?.steps ?? []
        guard !codes.isEmpty || !steps.isEmpty else { return Text(words) }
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

    /// The stretches of `words` that are code inline, by the places of their letters, none empty.
    static func spans(in words: AttributedString) -> [Range<Int>] {
        let letters = words.characters
        return words.runs[\.inlinePresentationIntent]
            .filter { ($0.0 ?? []).contains(.code) }
            .map { _, range in
                let lower = letters.distance(from: letters.startIndex, to: range.lowerBound)
                let upper = letters.distance(from: letters.startIndex, to: range.upperBound)
                return lower..<upper
            }
            .filter { !$0.isEmpty }
    }
}
