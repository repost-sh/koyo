import KoyoPhone
import KoyoWire
import SwiftUI

/// The zoom space as it stands (`TabSpace`): the tab, the session whose page it shows up close and
/// whose card the overview rings; which repository's page the overview stands on, where each page
/// is scrolled to, and how tall each page's name stands; where the space is going and where it
/// last settled, every frame of the move in between in `motion` alone; and the deck, from the page
/// it came from to the card it zooms back from. Each frame of a pinch moves `motion` only; what
/// else changes changes once, as a move begins or lands (`Space+Zoom`).
@MainActor
@Observable
final class Space {
    @ObservationIgnored let phone: Phone
    @ObservationIgnored let navigator: Navigator
    @ObservationIgnored let motion = SpaceMotion()
    /// A pinch in flight, whether this space currently holds phone updates, plus where the deck
    /// stood as a horizontal swipe began.
    @ObservationIgnored var pinch: Pinch?
    @ObservationIgnored private var holding = false
    @ObservationIgnored var deckSwiped: CGFloat?
    @ObservationIgnored var captureSnapshot: (() -> SpaceSnapshot?)?
    var focus: SessionID?
    var tab: SpaceTab?
    /// A newly opened session waiting one frame to mount before zooming in or sliding across.
    var pendingTransition: PendingTransition?
    /// Snapshot of the outgoing session sliding left while a newly spawned session slides in.
    var outgoingSlide: SpaceSnapshot?
    /// The repository's page the overview stands on.
    var position = ScrollPosition(idType: Project.Key.self)
    /// Where each page is scrolled to, which the space scrolls the tab's to as it zooms out; how
    /// far each was scrolled when it came to rest, which the zoom goes about; and how tall each
    /// page's name stands.
    var scrolls: [Project.Key: ScrollPosition] = [:]
    @ObservationIgnored var offsets: [Project.Key: CGFloat] = [:]
    var titles: [Project.Key: CGFloat] = [:]
    /// Where the space is going, 0 the tab's page and 1 zoomed out; whether the header is the
    /// session's, from a pinch closing on the page until the space is back at rest on it; and
    /// whether it rests on the tab's page, which then shows as it is and alone.
    var heading: CGFloat = 1
    var zoomedOut = true
    var upClose = false
    /// Where the space last came to rest, nil while it moves; automatically holds phone updates
    /// while moving (`nil`) and updates `cardsFollowing` whenever the space comes to rest.
    var settled: SpaceLevel? = .repo {
        didSet {
            if settled == nil {
                if !holding {
                    holding = true
                    phone.holdCards()
                }
            } else if let level = settled {
                cardsFollowing = level == .repo
                opened = level == .session
                if holding {
                    holding = false
                    phone.letCardsGo()
                }
            }
        }
    }
    private(set) var cardsFollowing = true
    /// Whether the tab's session is open: from when the space rests on its page until it's back at
    /// rest zoomed out, while its page shows whatever the home keeps of the sessions.
    private(set) var opened = false
    var drawn: CGFloat = 1
    /// Whether the deck shows, from a pinch toward it until the space is back on the overview,
    /// the overview's pages giving way to it, and whether it's there at rest; the repository whose
    /// page the deck came from; and the one whose card zooms between its page and its place.
    var deckShown = false
    var deckAtRest = false
    var deckAnchor = 0
    var deckFrom: Project.Key?
    var hidden: Project.Key?
    /// The status bar's bottom, the space's size, the room the overview's bottom takes, what a
    /// card's page keeps clear at its bottom, the keyboard left out (the tab's live page follows
    /// the keyboard, `SpaceMotion.bottom`), and the room a chat's composer takes over it
    /// (`ComposerRoom`).
    var status: CGFloat = 0
    var viewport = CGSize.zero
    var bottomBar: CGFloat = 0
    var pageBottom: CGFloat = 0
    var composer: CGFloat = 0
    var failure: PhoneFailure?

    /// The room the overview's bottom takes from the screen's bottom edge.
    var chrome: CGFloat { bottomBar + pageBottom }

    /// A deferred transition waiting one commit frame so newly mounted views can subscribe before
    /// animating.
    enum PendingTransition: Equatable {
        case zoom(SessionID)
        case slide(SessionID)
    }

    /// A pinch in flight: which level transition it drives, where the fingers touched down, and
    /// their latest scale.
    struct Pinch {
        enum Kind {
            case page(from: CGFloat, zoom: Zoom?)
            case deck(from: CGFloat)
        }

        var kind: Kind
        let location: CGPoint
        var magnification: CGFloat = 1
    }

    init(phone: Phone, navigator: Navigator) {
        self.phone = phone
        self.navigator = navigator
    }

    /// The sessions the space shows: those the home keeps, on the host shown, and the tab's while
    /// it's `opened`.
    var directory: Directory {
        Directory(
            phone,
            host: navigator.host,
            shown: navigator.shown,
            query: navigator.query,
            open: opened ? focus : nil
        )
    }

    /// The session the space is asked to open (`Navigator.opening`), once the pool lists it: its
    /// page is its card's, on its repository's page, so one this phone just made has nowhere to
    /// show before its host's list names it.
    var arriving: Route? {
        navigator.opening.flatMap { route in
            Directory(phone).place(of: route.session) == nil ? nil : route
        }
    }

    /// What every card is drawn with now.
    var context: CardContext {
        CardContext(
            motion: motion,
            focus: focus,
            tab: tab,
            status: status,
            header: status + Metrics.Header.height,
            chrome: chrome,
            pageBottom: pageBottom,
            composer: composer,
            viewport: viewport,
            upClose: upClose,
            touchable: settled == .repo,
            drawn: drawn,
            live: cardsFollowing,
            animating: settled != nil
        )
    }

    /// The grid of `repo`'s page as it's laid out now.
    func grid(of repo: Directory.Repo) -> OverviewGrid {
        OverviewGrid.page(
            of: repo,
            in: context,
            title: titles[repo.id] ?? Metrics.Home.titleRow,
            folded: navigator.folded
        )
    }

    /// The zoom about the tab's card on `repo`'s page; nil when the tab's card isn't on it.
    func zoom(on repo: Directory.Repo) -> Zoom? {
        let cards = OverviewGrid.cards(of: repo, folded: navigator.folded)
        guard let at = cards.firstIndex(where: { $0.id == focus }) else { return nil }
        let grid = grid(of: repo)
        let scrolled = (offsets[repo.id] ?? 0).clamped(to: 0...grid.room(in: viewport.height))
        return Zoom(
            page: CGRect(
                x: 0,
                y: scrolled,
                width: viewport.width,
                height: viewport.height
            ),
            card: grid.picture(at: at),
            crop: context.crop(of: cards[at], on: grid)
        )
    }

    /// The tab's session in `directory`, falling back to the unfiltered directory when filtered out.
    func focusedPlace(in directory: Directory) -> Directory.Found? {
        focus.flatMap { directory.place(of: $0) ?? Directory(phone).place(of: $0) }
    }

    /// The repository's page the overview stands on among `repos`: the one swiped to, else the
    /// tab's, else the first.
    func page(
        in directory: Directory,
        repos: [Directory.Repo],
        focused: Directory.Found? = nil
    ) -> Directory.Repo? {
        if let swiped = position.viewID(type: Project.Key.self),
            let matched = repos.first(where: { $0.id == swiped })
        {
            return matched
        }
        if let current = (focused ?? focusedPlace(in: directory))?.repo.id,
            let matched = repos.first(where: { $0.id == current })
        {
            return matched
        }
        return repos.first
    }

    /// The repository's page the overview stands on: the one swiped to, else the tab's.
    var page: Directory.Repo? {
        let directory = self.directory
        return page(in: directory, repos: directory.paged)
    }

    /// The tab's session where the pool lists it among those shown, with its repository; nil
    /// while there's no tab, or it's on no repository's page shown.
    var focused: Directory.Found? {
        focus.flatMap(directory.place(of:))
    }

    /// The zoom about the tab's card on the page it's on.
    var currentZoom: Zoom? {
        focused.flatMap { zoom(on: $0.repo) }
    }

    /// The scale a page's card is drawn at on the overview, its width's share of the page's.
    var cardScale: CGFloat {
        guard viewport.width > 0 else { return 1 }
        let width = OverviewGrid(width: viewport.width, top: 0, bottom: 0, page: 0).cardWidth
        return width / viewport.width
    }

    /// The place on the deck of the card in the middle, among `count`.
    func deckMiddle(of count: Int) -> Int {
        Int(motion.deckAt.rounded()).clamped(to: 0...max(0, count - 1))
    }

    /// Stands the overview on `repo`'s page.
    func stand(on repo: Directory.Repo?) {
        guard let repo else { return }
        position.scrollTo(id: repo.id)
    }

    /// Stands the overview on `repo`'s page, its card on the deck the one that zooms.
    func stand(zoomingInto repo: Directory.Repo) {
        stand(on: repo)
        hidden = repo.id
    }

    /// Makes `session` the tab, the space standing on its repository's page, and lets the one
    /// before go: a terminal's page is attached live, starting on the last screen it showed
    /// here; a chat's is followed.
    func take(_ session: Session) {
        guard session.id != focus || tab == nil else { return }
        focus = session.id
        stand(on: Directory(phone).place(of: session.id)?.repo)
        tab?.letGo()
        let taken = SpaceTab.opening(session.route, phone: phone).tab
        if !upClose { taken.putAway() }
        tab = taken
    }

    /// Scrolls the tab's page, unfolding the tab's worktree, so its card stands clear of the
    /// overview's bottom once zoomed out, when none of it is in sight where the page stands, as
    /// when the session came up close from the list or another took its place there; a card in
    /// sight, as one touched or pinched open is, leaves the page as it stands. Up close, the page
    /// fills the view wherever the cards are.
    func reveal() {
        guard let found = focused else { return }
        navigator.folded.remove(found.place.id)
        let cards = OverviewGrid.cards(of: found.repo, folded: navigator.folded)
        guard let at = cards.firstIndex(where: { $0.id == focus }) else { return }
        let grid = grid(of: found.repo)
        let standing = offsets[found.repo.id] ?? 0
        guard !grid.shows(at, offset: standing, in: viewport.height, under: status) else { return }
        let offset = grid.offset(revealing: at, in: viewport.height)
        offsets[found.repo.id] = offset
        scrolls[found.repo.id] = ScrollPosition(y: offset)
    }

    /// Makes the card under or nearest to `location`, on the page showing, the tab, as a pinch
    /// opens on it.
    func focusCard(at location: CGPoint) {
        guard let shown = page else { return }
        let under = grid(of: shown).nearestCard(at: location, offset: offsets[shown.id] ?? 0)
        let cards = OverviewGrid.cards(of: shown, folded: navigator.folded)
        if let under, cards.indices.contains(under) { take(cards[under]) }
    }

    /// Updates the discrete keyboard-visible flag from the current bottom safe-area insets.
    func updateKeyboardUp() {
        let up = motion.bottom > pageBottom + 1
        if motion.keyboardUp != up { motion.keyboardUp = up }
    }

    /// Switches the header between the overview's, none, and the session's at once: they don't
    /// morph into each other.
    func showZoomedOut(_ shown: Bool) {
        guard shown != zoomedOut else { return }
        withTransaction(\.disablesAnimations, true) { zoomedOut = shown }
    }
}
