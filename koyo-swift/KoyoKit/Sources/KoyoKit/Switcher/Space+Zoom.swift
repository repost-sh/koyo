import KoyoPhone
import KoyoWire
import SwiftUI

/// How the space moves between its levels: a pinch, a deck swipe, a card touched, the deck's
/// backdrop touched, back. What changes besides `motion` changes once as a move begins, the cards
/// around the tab coming and holding still (`Phone.holdCards`), and once as it lands, the cards
/// following their sessions again and a terminal's page drawn for the scale it rests at.
extension Space {
    /// A pinch begins, at `location`, its fingers going apart while `opening`: on the page,
    /// closing zooms out about the tab's card onto the home's overview, the keyboard away; on the
    /// overview, opening zooms into the card under the fingers, closing shrinks the page into its
    /// card on the deck; on the deck, opening grows the card under the fingers into its page.
    /// True when it leaves the tab's page, as the home then shows its overview.
    func begin(at location: CGPoint, opening: Bool) -> Bool {
        settled = nil
        hold()
        if deckShown {
            pinch = Pinch(kind: .deck(from: motion.deck), location: location)
            deckAtRest = false
            let layout = DeckLayout(page: viewport)
            let repos = directory.paged
            let under = deckMiddle(of: repos.count) + (layout.card(at: location) ?? 0)
            if repos.indices.contains(under) { stand(zoomingInto: repos[under]) }
            return false
        } else if motion.progress < 0.5 {
            let start = motion.progress
            leavePage(revealing: true)
            pinch = Pinch(kind: .page(from: start, zoom: currentZoom), location: location)
            return true
        } else if !opening {
            navigator.blurSearch()
            beginDeck(at: location)
            return false
        } else {
            navigator.blurSearch()
            beginOverviewPage(from: motion.progress, at: location)
            return false
        }
    }

    /// Begins a pinch from the overview into the card under or nearest to `location`.
    private func beginOverviewPage(from start: CGFloat, at location: CGPoint) {
        heading = 0
        focusCard(at: location)
        pinch = Pinch(kind: .page(from: start, zoom: currentZoom), location: location)
    }

    /// Begins a pinch from the overview out to the deck, standing the deck on the page shown.
    private func beginDeck(at location: CGPoint) {
        pinch = Pinch(kind: .deck(from: 0), location: location)
        let repos = directory.paged
        guard !repos.isEmpty else { return }
        let positioned = position.viewID(type: Project.Key.self)
        let index =
            positioned.flatMap { id in repos.firstIndex { $0.id == id } }
            ?? focus.flatMap { id in
                repos.firstIndex { repo in
                    repo.places.contains { $0.sessions.contains { $0.id == id } }
                }
                    ?? Directory(phone).place(of: id).flatMap { found in
                        repos.firstIndex { $0.id == found.repo.id }
                    }
            }
            ?? 0
        let shown = repos[index]
        motion.deckAt = CGFloat(index)
        if deckAnchor != index { deckAnchor = index }
        deckFrom = shown.id
        hidden = shown.id
        deckShown = true
    }

    /// The pinch moved to `magnification`.
    func change(to magnification: CGFloat) {
        guard let active = pinch else { return }
        pinch?.magnification = magnification
        switch active.kind {
        case .page(let start, _) where start >= 0.5 && magnification < 1 - Zoom.pinchDeadzone:
            motion.progress = 1
            heading = 1
            showZoomedOut(true)
            beginDeck(at: active.location)
            pinch?.magnification = magnification
        case .deck(let start) where start < 0.5 && magnification > 1 + Zoom.pinchDeadzone:
            motion.deck = 0
            deckShown = false
            hidden = nil
            deckFrom = nil
            beginOverviewPage(from: 1, at: active.location)
            pinch?.magnification = magnification
        default:
            break
        }
        switch pinch?.kind {
        case .page(let start, let zoom)?:
            guard let zoom else { return }
            let next = zoom.progress(pinch: magnification, from: start)
            if motion.progress != next { motion.progress = next }
            if start >= 0.5 { showZoomedOut(motion.progress >= 0.5) }
        case .deck(let start)?:
            let next = DeckLayout(page: viewport).progress(pinch: magnification, from: start)
            if motion.deck != next { motion.deck = next }
        case nil:
            break
        }
    }

    /// The pinch ended at `magnification`, moving at `velocity`: it settles on whichever side it
    /// went far enough toward.
    func end(at magnification: CGFloat, velocity: CGFloat) {
        let begun = pinch
        pinch = nil
        switch begun?.kind {
        case .page(let start, let zoom)?:
            let speed = zoom?.progressVelocity(pinch: velocity, from: start) ?? 0
            let level = SpaceLevel(progress: start, deck: 0).settles(pinch: magnification)
            settle(at: level == .session ? 0 : 1, speed: speed)
        case .deck(let start)?:
            let speed = DeckLayout(page: viewport).progressVelocity(pinch: velocity, from: start)
            let level = SpaceLevel(progress: 1, deck: start).settles(pinch: magnification)
            settleDeck(at: level == .deck ? 1 : 0, speed: speed)
        case nil:
            break
        }
    }

    /// The system took the pinch away before the fingers left, as it may: it settles from where
    /// the fingers last were, as a pinch let go there does.
    func pinchTakenAway() {
        guard let active = pinch else { return }
        end(at: active.magnification, velocity: 0)
    }

    /// Pans the deck horizontally by `translation` across `count` repositories spaced by `step`.
    func swipeDeck(translation: CGFloat, step: CGFloat, count: Int) {
        let start = deckSwiped ?? motion.deckAt
        deckSwiped = start
        motion.deckAt = RepoDeck.swipeOffset(
            from: start,
            translation: translation,
            step: step,
            count: count
        )
        let anchor = deckMiddle(of: count)
        if deckAnchor != anchor { deckAnchor = anchor }
    }

    /// Settles a horizontal deck swipe released at `velocity` across `count` repositories.
    func endDeckSwipe(velocity: CGFloat, step: CGFloat, count: Int) {
        let start = deckSwiped ?? motion.deckAt
        deckSwiped = nil
        let target = RepoDeck.settleTarget(
            from: start,
            current: motion.deckAt,
            velocity: velocity,
            step: step,
            count: count
        )
        let anchor = Int(target)
        if deckAnchor != anchor { deckAnchor = anchor }
        withAnimation(Zoom.settling()) { motion.deckAt = target }
    }

    /// Settles the zoom on `target`, 0 the tab's page, 1 the overview, from moving at `speed`, its
    /// progress a second. Zooming out, the tab's page is scrolled to its card, unless the page was
    /// scrolled already, `revealing` false. With no tab on a page shown there's no page to settle
    /// on, and the overview stays.
    func settle(at target: CGFloat, speed: CGFloat = 0, revealing: Bool = true) {
        guard focused != nil || target == 1 else { return settle(at: 1) }
        settled = nil
        hold()
        if target == 1 {
            leavePage(revealing: revealing)
        } else {
            if !upClose { Keyboard.dismiss() }
            heading = 0
        }
        let away = target - motion.progress
        withAnimation(Zoom.settling(velocity: away == 0 ? 0 : speed / away)) {
            motion.progress = target
        } completion: { [weak self] in
            self?.land(at: target)
        }
    }

    /// The zoom came to rest on `target`, unless another move took it since: the cards follow
    /// their sessions again; on the page, it shows as it is, its header the session's and its
    /// terminal's keyboard back; on the overview, its cards open at a touch.
    private func land(at target: CGFloat) {
        guard pinch == nil, motion.progress == target, heading == target else { return }
        phone.letCardsGo()
        if target == 0 {
            showZoomedOut(false)
            upClose = true
            settled = .session
            drawn = 1
            navigator.dismissSearch()
            tab?.bringBack()
        } else {
            settled = .repo
            drawn = cardScale
            tab?.putAway()
        }
    }

    /// The space leaves the tab's page: the overview's header, its cards around the tab, its
    /// keyboard away and, `revealing`, its card scrolled into sight.
    private func leavePage(revealing: Bool) {
        showZoomedOut(true)
        heading = 1
        tab?.putAway()
        if !navigator.searching { Keyboard.dismiss() }
        guard upClose || motion.progress < 0.5 else { return }
        upClose = false
        if revealing { reveal() }
    }

    /// Settles the deck on `target`, 0 a repository's overview, 1 the deck, carrying `speed` (its
    /// progress a second) into the spring.
    func settleDeck(at target: CGFloat, speed: CGFloat = 0) {
        settled = nil
        hold()
        let away = target - motion.deck
        let initial = away == 0 ? 0 : (speed / away).clamped(to: -10...10)
        withAnimation(Zoom.settling(velocity: initial)) {
            motion.deck = target
        } completion: { [weak self] in
            self?.landDeck(at: target)
        }
    }

    /// The deck came to rest on `target`, unless another move took it since.
    private func landDeck(at target: CGFloat) {
        guard pinch == nil, motion.deck == target else { return }
        phone.letCardsGo()
        hidden = nil
        if target == 1 {
            deckAtRest = true
            settled = .deck
            drawn = cardScale * Metrics.Deck.scale
            navigator.dismissSearch()
        } else {
            deckShown = false
            deckFrom = nil
            settled = .repo
            drawn = cardScale
        }
    }

    /// Zooms from the deck into `repo`'s overview, its card growing from where it stands into its
    /// page. Ignored while a horizontal deck swipe is in flight.
    func zoomInto(_ repo: Directory.Repo) {
        guard deckSwiped == nil else { return }
        stand(zoomingInto: repo)
        deckAtRest = false
        settleDeck(at: 0)
    }

    /// Closes the deck back onto the overview it came from, as a pinch back in does, its card
    /// growing into its page from wherever the deck has it now.
    func dismissDeck() {
        let repos = directory.paged
        guard let from = repos.first(where: { $0.id == deckFrom }) ?? repos.first else { return }
        zoomInto(from)
    }

    /// The cards hold still for the move, the tab's chat's page going on.
    private func hold() {
        guard case .chat(let chat)? = tab else { return phone.holdCards(following: nil) }
        phone.holdCards(following: chat.session.key)
    }
}
