import KoyoPhone
import KoyoWire
import SwiftUI

/// The sessions the space opens, goes back from, switches between, makes and closes.
extension Space {
    /// Back to the home as it shows, `display`: to the list at once, nothing on the way animating,
    /// the tab let go, its keyboard put away first, as UIKit's own navigation ends editing as a
    /// page leaves, so the keyboard goes down over the list as it comes; or zoomed out to the
    /// overview.
    func back(to display: HomeDisplay) {
        guard display == .list else { return settle(at: 1) }
        toList()
    }

    /// To the list at once, nothing on the way animating, the tab and its keyboard let go.
    private func toList() {
        tab?.putAway()
        Keyboard.dismiss()
        withTransaction(\.disablesAnimations, true) {
            motion.progress = 1
            heading = 1
            upClose = false
            settled = .repo
            drawn = cardScale
            showZoomedOut(true)
            tab?.letGo()
            tab = nil
        }
    }

    /// Opens `route`'s session up close: it becomes the tab, at once over the list (`covered`),
    /// over another session, or when the overview keeps no card of it to zoom from, nothing on the
    /// way animating, else zooming in about its card.
    func openUpClose(_ route: Route, covered: Bool) {
        navigator.opening = nil
        let carded = directory.place(of: route.session) != nil
        let taken = SpaceTab.opening(route, phone: phone)
        if taken.focus != focus || tab == nil {
            tab?.putAway()
            tab?.letGo()
            focus = taken.focus
            tab = taken.tab
            stand(on: Directory(phone).place(of: taken.focus)?.repo)
        }
        guard covered || heading == 0 || !carded else { return settle(at: 0) }
        if navigator.searching || !navigator.query.isEmpty {
            navigator.dismissSearch()
        } else {
            Keyboard.dismiss()
        }
        withTransaction(\.disablesAnimations, true) {
            motion.deck = 0
            motion.progress = 0
            deckShown = false
            deckAtRest = false
            hidden = nil
            heading = 0
            upClose = true
            settled = .session
            drawn = 1
            showZoomedOut(false)
        }
        tab?.bringBack()
    }

    /// Opens `session` from the overview: it becomes the tab, and the space zooms in about it.
    func open(_ session: Session) {
        take(session)
        settle(at: 0)
    }

    /// Goes to the worktree `place` from the header's list: the overview, on its repository's
    /// page, scrolled to its section; up close, zoomed out to it.
    func choose(_ place: Directory.Place) {
        guard
            let repo = directory.paged.first(where: { repo in
                repo.places.contains { $0.id == place.id }
            }),
            let section = repo.places.firstIndex(where: { $0.id == place.id })
        else { return }
        stand(on: repo)
        let offset = grid(of: repo).offset(showing: section, under: status, in: viewport.height)
        offsets[repo.id] = offset
        scrolls[repo.id] = ScrollPosition(y: offset)
        if motion.progress < 1 { settle(at: 1, revealing: false) }
    }

    /// The tab was closed on its host, by any device: up close, the home shows as it did,
    /// `display`; the overview stays without it.
    func tabEnded(display: HomeDisplay) {
        if heading == 0 {
            if display == .list { toList() } else { settle(at: 1) }
        }
        tab?.putAway()
        tab = nil
        focus = nil
        if motion.progress < 1 { settle(at: 1) }
    }

    /// Closes the tab: a terminal asks first where the Mac asks, as its page does; a chat as its
    /// card would, through `close`.
    func closeFocus(_ session: Session, close: (Session) -> Void) {
        if case .terminal(let terminal) = tab, case .terminal = session {
            Task { await terminal.askToClose() }
        } else if case .chat(let chat) = tab, case .terminal = session,
            let terminals = chat.terminals
        {
            Task { await terminals.askToClose() }
        } else {
            close(session)
        }
    }

    /// Closes `session` on every device: the tab through its own, whose page goes once the host
    /// has it closed; another as its card says it.
    func closeNow(_ session: Session) {
        guard session.id == focus, let tab else {
            Task { failure = await phone.perform(session.closeRequest) }
            return
        }
        Task { await tab.close() }
    }

    /// A new session of `kind` in `worktree`, opened.
    func make(_ kind: SessionKind, in worktree: Worktree?) {
        guard let worktree else { return }
        Task { failure = await navigator.make(kind, in: worktree) }
    }
}
