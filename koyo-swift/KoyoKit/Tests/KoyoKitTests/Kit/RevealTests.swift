import QuartzCore
import Testing

@testable import KoyoKit

/// An answer revealed as it streams in shows its words one after the other, each within the lag
/// of coming however much comes at once, the words that come next after those before them; and
/// its new letters are read into words, each with the spaces after it.
struct RevealTests {
    @Test func wordsShowInOrderEachWithinTheLagOfComing() {
        var pace = RevealPace()
        let first = pace.times(for: [5, 300, 4], at: 10)
        #expect(first == first.sorted() && first[0] > 10)
        #expect(first.allSatisfy { $0 <= 10 + Metrics.Chat.revealLag + 1e-9 })
        let next = pace.times(for: [6], at: 10.01)
        #expect(next[0] > first[2] && next[0] <= 10.01 + Metrics.Chat.revealLag + 1e-9)
        #expect(pace.times(for: [3], at: 20)[0] == 20 + 3 / Metrics.Chat.revealPace)
    }

    @Test func newLettersAreReadIntoWordsWithTheirSpaces() {
        let text = Array("The last line  of a fi")
        #expect(
            MarkdownReading.words(of: text, from: 4).map { String(text[$0]) } == [
                "last ", "line  ", "of ", "a ", "fi",
            ]
        )
    }
}
