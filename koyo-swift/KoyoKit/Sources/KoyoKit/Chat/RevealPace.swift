import QuartzCore

/// The pace an answer's words show at as they come (`AnswerReveal`): one after the other, at
/// `Metrics.Chat.revealPace` letters a second at least and faster as more waits, so each shows
/// within `Metrics.Chat.revealLag` of coming.
struct RevealPace {
    /// When the last word given a time shows.
    private(set) var frontier: CFTimeInterval = -.infinity

    /// When each of `words`, by how many letters each is, which came at `time`, shows: the first
    /// after the last word before them, or at once, each as the pace reaches its last letter.
    mutating func times(for words: [Int], at time: CFTimeInterval) -> [CFTimeInterval] {
        let start = max(frontier, time)
        let room = time + Metrics.Chat.revealLag - start
        let letters = Double(words.reduce(0, +))
        let pace = room > 0 ? max(Metrics.Chat.revealPace, letters / room) : .infinity
        var at = start
        let times = words.map { count in
            at += Double(count) / pace
            return at
        }
        frontier = at
        return times
    }
}
