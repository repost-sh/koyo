import Observation
import SwiftUI
import UIKit

/// The lens over a tab's strip: pressed, the strip's pill lifts into glass and goes to the page
/// under the finger, then with it; held or dragged, the pages themselves slide by under it, a whole
/// screen for each place along the strip, as fast as the finger goes; and let go, they come to rest
/// on the page under it, which is the one the person is on. Taken away from the strip, they go back
/// to the page it set out from. A quick touch is a tap, which goes to its page as the pager slides.
/// Every move is a spring's, stepped at the display's pace, so a finger that turns back mid-way
/// turns all of it back.
@MainActor
@Observable
final class PaneLens {
    private enum Phase {
        case resting
        /// A finger is down, the pages the pager's still; or the lens's, caught before they rested.
        case pressed
        case caught
        case sliding
        /// Let go, on the way to rest on a page.
        case settling
    }

    /// Where the lens is, in pages, how far it's lifted off the strip, and how fast it goes.
    private(set) var place: CGFloat = 0
    private(set) var lift: CGFloat = 0
    private(set) var speed: CGFloat = 0
    /// The page under the lens while the pages slide, whose name shows over the strip; nil while
    /// they don't.
    private(set) var hovered: Int?
    /// How many times the pages were let go on another page, each felt.
    private(set) var landings = 0

    /// Whether the pages may be slid, not while the pager is on its way to one.
    @ObservationIgnored var maySlide: () -> Bool = { true }
    /// Has the pager show the place given, in pages.
    @ObservationIgnored var onSlide: (CGFloat) -> Void = { _ in }
    /// The pages came to rest on one, which the person is on from now on.
    @ObservationIgnored var onLand: () -> Void = {}

    /// How long a finger rests on the strip before the pages come to it.
    static let hold: TimeInterval = 0.16

    @ObservationIgnored private var phase = Phase.resting
    /// The page the person is on, and the place the lens is bound for, in pages: the finger's, that
    /// page's while the finger is away, or the one it was let go on.
    @ObservationIgnored private var current = 0
    @ObservationIgnored private var under: CGFloat = 0
    @ObservationIgnored private var pressed: TimeInterval = 0
    @ObservationIgnored private var going = Sprung(spring: .init(duration: 0.2, bounce: 0.1))
    @ObservationIgnored private var lifting = Sprung(spring: .init(duration: 0.34, bounce: 0.36))
    @ObservationIgnored private var sliding = Sprung(spring: .init(duration: 0.26, bounce: 0))
    @ObservationIgnored private var link: CADisplayLink?

    /// A finger came down on the strip at `page`, in pages, while the pager shows `shown`.
    func press(at page: CGFloat, showing shown: CGFloat) {
        let settling = phase == .settling
        current = Int((settling ? under : shown).rounded())
        if lift < 0.05 { going.jump(to: shown) }
        sliding.jump(to: shown)
        under = page
        pressed = 0
        phase = settling ? .caught : .pressed
        if link == nil { link = .running(atLeast: 80) { [weak self] in self?.tick() } }
    }

    /// The finger went to `page`, off the strip when `away`; `dragged` once it's gone farther than
    /// a tap does.
    func move(to page: CGFloat, away: Bool, dragged: Bool) {
        under = away ? CGFloat(current) : page
        if dragged { slide() }
    }

    /// The finger lifted: the page it tapped, for the pager to go to; nil when the pages are the
    /// lens's to bring to rest, slid or caught on their way.
    func release() -> Int? {
        let page = Int(under.rounded())
        switch phase {
        case .pressed:
            phase = .resting
            return page
        case .caught, .sliding:
            if page != current { landings += 1 }
            under = CGFloat(page)
            phase = .settling
            hovered = nil
            return nil
        case .resting, .settling:
            return nil
        }
    }

    /// The touch was taken away: the pages go back where they were.
    func cancel() {
        under = CGFloat(current)
        _ = release()
    }

    /// Lets the pages go at once, as what they are changes or the pager takes them elsewhere.
    func stop() {
        guard phase != .resting, phase != .pressed else { return }
        phase = .resting
        hovered = nil
    }

    /// Ends it all at once, as the strip leaves the screen.
    func finish() {
        phase = .resting
        lifting.jump(to: 0)
        publish()
        rest()
    }

    /// Steps every spring by `time`.
    func step(_ time: TimeInterval) {
        pressed += time
        if pressed >= Self.hold { slide() }
        lifting.target = phase == .resting || phase == .settling ? 0 : 1
        if phase != .resting { going.target = under }
        lifting.step(time)
        going.step(time)
        publish()
        if phase == .sliding || phase == .settling {
            sliding.target = Self.shown(at: under)
            sliding.step(time)
            onSlide(sliding.value)
        }
        if phase == .settling, sliding.rests {
            phase = .resting
            onLand()
        }
        if phase == .resting, lifting.rests { rest() }
    }

    /// Where the pages are for a finger at `place` along the strip: on a page while it's near that
    /// page's middle, so a finger that trembles there doesn't shake a whole screen, and between two
    /// as it goes from one to the next.
    static func shown(at place: CGFloat) -> CGFloat {
        let low = place.rounded(.down)
        return low + ((place - low - 0.14) / 0.72).eased
    }

    /// Has the pages follow the finger from now on: caught, they're the lens's already.
    private func slide() {
        if phase == .caught || (phase == .pressed && maySlide()) { phase = .sliding }
    }

    private func publish() {
        if place != going.value { place = going.value }
        if lift != lifting.value { lift = lifting.value }
        if speed != going.velocity { speed = going.velocity }
        let page = phase == .sliding ? Int(under.rounded()) : nil
        if hovered != page { hovered = page }
    }

    private func tick() {
        guard let link else { return }
        step(min(link.targetTimestamp - link.timestamp, 1 / 30))
    }

    private func rest() {
        link?.invalidate()
        link = nil
    }
}
