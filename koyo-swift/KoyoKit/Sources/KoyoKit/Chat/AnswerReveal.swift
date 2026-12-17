import Observation
import QuartzCore

/// An answer as its page reveals it while it streams in (`AnswerView`), by drawing alone: its text
/// is laid out as it came, so its row stands as tall as what came, and each of its words is given
/// the time it shows at (`times`, `held`), at the pace (`RevealPace`), from which it fades in over
/// `Metrics.Chat.fadeIn` on the display's clock, `now` (`MarkdownRenderer`); a word not yet due is
/// drawn clear. The clock moves a refresh at a time only while a word is still to show or to fade
/// in. It reveals from when the answer streams until it ends and every word has faded in.
@MainActor
@Observable
final class AnswerReveal {
    /// Whether it reveals the answer now, and the display's clock now, while a word is still to
    /// show or to fade in.
    private(set) var revealing = false
    private(set) var now: CFTimeInterval = 0

    /// Whether the answer still streams, which a word it cut short waits on.
    @ObservationIgnored private(set) var streams = false
    @ObservationIgnored private var pace = RevealPace()
    /// The latest time a word was given to show at, which the clock runs past by a fade.
    @ObservationIgnored private var last: CFTimeInterval = 0
    /// What steps the clock at the display's refresh, while a word is still to show or to fade
    /// in.
    @ObservationIgnored private var link: CADisplayLink?

    /// The answer `streams` now, or no longer: while it does, what comes from now on is revealed.
    func take(streams: Bool) {
        self.streams = streams
        guard streams || revealing else { return }
        let time = CACurrentMediaTime()
        if streams, !revealing {
            revealing = true
            pace = RevealPace()
            now = time
        }
        settle(at: time)
    }

    /// When each of `words`, which came now, by how many letters each is, shows: in order, at
    /// the pace.
    func times(for words: [Int]) -> [CFTimeInterval] {
        let time = CACurrentMediaTime()
        let times = pace.times(for: words, at: time)
        reach(times.last ?? time, at: time)
        return times
    }

    /// When a word the stream cut short, which came now, shows unless more of it comes first:
    /// once as long as the lag has passed, after every word given a time before it.
    func held() -> CFTimeInterval {
        let time = CACurrentMediaTime()
        let at = time + Metrics.Chat.revealLag
        reach(at, at: time)
        return at
    }

    /// The page leaves: every word shows at once, and nothing runs.
    func finish() {
        link?.invalidate()
        link = nil
        if revealing { revealing = false }
        last = 0
    }

    /// A word is given `at` to show at, at `time`: the clock runs until it has faded in without
    /// mutating `@Observable` `now` synchronously inside a view body evaluation.
    private func reach(_ at: CFTimeInterval, at time: CFTimeInterval) {
        last = max(last, at)
        settle(at: time)
    }

    /// A refresh of the display: the clock moves.
    func step() {
        let time = CACurrentMediaTime()
        now = time
        settle(at: time)
    }

    /// Runs a refresh at a time while a word is still to show or to fade in, and stops once none
    /// is; once the answer ended too, it reveals no more.
    private func settle(at time: CFTimeInterval) {
        let waits = last > 0 && time < last + Metrics.Chat.fadeIn
        if waits, link == nil {
            let link = CADisplayLink(
                target: LinkTarget { [weak self] in self?.step() },
                selector: #selector(LinkTarget.step)
            )
            link.preferredFrameRateRange = CAFrameRateRange(
                minimum: 60,
                maximum: 120,
                preferred: 120
            )
            link.add(to: .main, forMode: .common)
            self.link = link
        } else if !waits {
            link?.invalidate()
            link = nil
            if !streams { finish() }
        }
    }
}
