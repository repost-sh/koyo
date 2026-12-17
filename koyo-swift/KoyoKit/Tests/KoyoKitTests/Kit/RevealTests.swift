import Foundation
import Observation
import QuartzCore
import Testing
import os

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
            MarkdownReading.words(of: text[4...], offset: 4).map { String(text[$0]) } == [
                "last ", "line  ", "of ", "a ", "fi",
            ]
        )
    }

    /// `MarkdownReading.fresh` must not subscribe its caller (`MarkdownView.body`) to
    /// `AnswerReveal.now`, which advances at 120 Hz on a `CADisplayLink`.
    @MainActor
    @Test func freshDoesNotObserveRevealClock() {
        let reading = MarkdownReading()
        let reveal = AnswerReveal()
        reveal.take(streams: true)
        defer { reveal.finish() }
        let block = MarkdownBlock.paragraph(AttributedString("Hello world "))
        let observedClock = OSAllocatedUnfairLock(initialState: false)
        withObservationTracking {
            _ = reading.fresh(block, reveal: reveal)
        } onChange: {
            observedClock.withLock { $0 = true }
        }
        reveal.step()
        #expect(!observedClock.withLock { $0 })
    }

    /// Idle completed answers must not trigger `@Observable` writes when `take(streams: false)` or
    /// `finish()` runs on appear or animation pause.
    @MainActor
    @Test func idleRevealDoesNotInvalidateWhenTakingCompletedOrFinishing() {
        let reveal = AnswerReveal()
        let changed = OSAllocatedUnfairLock(initialState: false)
        withObservationTracking {
            _ = (reveal.revealing, reveal.now)
        } onChange: {
            changed.withLock { $0 = true }
        }
        reveal.take(streams: false)
        reveal.finish()
        #expect(!changed.withLock { $0 } && !reveal.revealing)
    }
}
