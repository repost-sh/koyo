import KoyoPhone
import KoyoWire
import SwiftUI

/// A session's page and the overview of its host's tabs as one space at two zooms (`Zoom`): the
/// tab's page, a terminal's or a chat's, is its card seen up close, and a pinch only changes the
/// zoom, the whole grid scaling about the tab's card with its neighbours around it, the page's own
/// live drawing shrinking into the card with nothing swapped. Pinched shut past its threshold, or
/// from the home's eye, it settles on the overview: a page of cards two by two for each of the
/// host's worktrees with sessions open, the tab ringed white, the host, the worktree's name and a
/// dot a page at the bottom. A card pinched open or touched, or `✕`, settles on that tab's page.
/// Less than the threshold springs back, and a pinch past either end gives, less and less, then
/// springs back, carrying on as fast as the fingers went. The space is the whole screen: the
/// header is shared, floats over it and never moves, only `<` turning into `✕` while the space
/// isn't at rest on the page; the overview's bottom and its black canvas come as a pinch closes
/// and go as one opens, at once, not with the zoom. The overview is drawn in the dark appearance
/// whatever the system's, as its header is and Rex's overview is; a terminal's page reads light
/// or dark on its terminal's ground, a chat's in the system's appearance, its words going under
/// the header's soft edge.
struct TabSpace: View {
    let phone: Phone
    @State private var progress: CGFloat
    /// Where a pinch in flight began.
    @State private var pinchStart: CGFloat?
    @State private var focus: SessionID?
    @State private var tab: SpaceTab?
    @State private var picked: DeviceKey?
    /// The worktree page the space stands on, by its id: the tab's up close, any swiped to while
    /// zoomed out.
    @State private var position: ScrollPosition
    /// How far each worktree's page of cards is dragged up.
    @State private var offsets: [String: CGFloat] = [:]
    /// A drag of the overview in flight, up and down its page or across to another.
    @State private var dragging: Dragging?
    @State private var viewport = CGSize.zero
    /// The header's bottom and the room the screen keeps at its bottom edge, whether the
    /// keyboard is up or not; and what the page keeps clear at its bottom: that room, or the
    /// keyboard while it's up.
    @State private var insets = EdgeInsets()
    @State private var pageBottom: CGFloat = 0
    /// Where the space is going, 0 the tab's page and 1 the overview.
    @State private var heading: CGFloat
    /// Whether `✕` stands where `<` was: from the moment a pinch closes on the page until the
    /// space is back at rest on it.
    @State private var closeShown: Bool
    @State private var adding = false
    @State private var closing: Session?
    @State private var failure: PhoneFailure?
    @Environment(Navigator.self) private var navigator
    /// The system's appearance, which a chat's page is drawn in.
    @Environment(\.colorScheme) private var scheme

    /// Which way a drag of the overview goes, as it set out: up and down the page, from how far
    /// it was dragged up, or across, which the pages' own scrolling takes.
    private enum Dragging {
        case page(from: CGFloat)
        case across
    }

    init(phone: Phone, entry: Entry) {
        self.phone = phone
        let taken = SpaceTab.taken(at: entry, phone: phone)
        let at: CGFloat = taken == nil ? 1 : 0
        _progress = State(initialValue: at)
        _heading = State(initialValue: at)
        _closeShown = State(initialValue: taken == nil)
        _focus = State(initialValue: taken?.focus)
        _tab = State(initialValue: taken?.tab)
        _position = State(
            initialValue: ScrollPosition(
                page: taken.flatMap { Directory(phone).place(of: $0.focus)?.place }
            )
        )
    }

    var body: some View {
        let directory = Directory(phone)
        let found = focus.flatMap(directory.place(of:))
        let host = directory.shown(picked: picked, current: found?.host.id)
        let places = host?.places ?? []
        let shown = host?.page(position.viewID(type: String.self), current: found?.place.id)
        let underHeader = heading == 0 && tab?.scrollsUnderHeader == true
        GeometryReader { screen in
            GeometryReader { safe in
                GeometryReader { space in
                    ScrollView(.horizontal) {
                        LazyHStack(spacing: 0) {
                            ForEach(places) { place in
                                canvas(place, size: space.size)
                                    .frame(width: space.size.width, height: space.size.height)
                                    .id(place.id)
                            }
                        }
                        .scrollTargetLayout()
                    }
                    .scrollTargetBehavior(.paging)
                    .scrollPosition($position)
                    .scrollDisabled(progress < 1)
                    .scrollIndicators(.hidden)
                    .scrollEdgeEffectHidden(true, for: underHeader ? [.bottom, .horizontal] : .all)
                    .scrollEdgeEffectStyle(.soft, for: .top)
                    .overlay {
                        if places.isEmpty, progress == 1 {
                            Text(Words.noSessions).foregroundStyle(Palette.muted)
                        }
                    }
                    .overlay(alignment: .bottom) {
                        if let host {
                            OverviewBottom(
                                hosts: directory.hosts.map(\.device),
                                host: host.device,
                                places: places,
                                shown: shown
                            ) { picked in
                                pick(picked, in: directory)
                            } add: {
                                adding = true
                            }
                            .padding(.bottom, insets.bottom)
                            .opacity(heading)
                            .animation(heading == 1 ? Zoom.coming : Zoom.going, value: heading)
                            .allowsHitTesting(progress == 1)
                        }
                    }
                    .overlay(alignment: .top) {
                        FailureBanner(failure: failure, host: host?.device)
                            .padding(.top, insets.top)
                    }
                    .onAppear {
                        viewport = space.size
                        stand(on: shown)
                    }
                    .onChange(of: space.size) { _, size in
                        viewport = size
                        stand(on: shown)
                    }
                }
                .ignoresSafeArea()
                .onAppear { insets = safe.safeAreaInsets }
                .onChange(of: safe.safeAreaInsets) { _, now in insets = now }
            }
            .ignoresSafeArea(.keyboard)
            .onAppear { pageBottom = screen.safeAreaInsets.bottom }
            .onChange(of: screen.safeAreaInsets.bottom) { _, now in pageBottom = now }
        }
        .environment(\.colorScheme, .dark)
        .background {
            ZStack {
                Palette.switcher
                (tab?.ground ?? Palette.canvas)
                    .opacity(1 - heading)
                    .environment(\.colorScheme, tab?.isDark(in: scheme) == false ? .light : .dark)
            }
            .animation(heading == 1 ? Zoom.coming : Zoom.going, value: heading)
            .environment(\.colorScheme, .dark)
            .ignoresSafeArea()
        }
        .simultaneousGesture(pinching)
        .accessibilityAction(named: Words.allSessions) { settle(at: 1) }
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackgroundVisibility(underHeader ? .automatic : .hidden, for: .navigationBar)
        .toolbarColorScheme(
            progress < 0.5 && tab?.isDark(in: scheme) == false ? .light : .dark,
            for: .navigationBar
        )
        .navigationBarBackButtonHidden(closeShown)
        .toolbar {
            SwitcherToolbar(
                found: found,
                closeShown: closeShown,
                width: max(
                    0,
                    viewport.width - Metrics.Page.headerLeading - Metrics.Page.headerTrailing
                ),
                settle: { settle(at: $0) },
                choose: choose,
                make: make,
                closeTab: closeFocus,
                stop: tab?.stop
            )
        }
        .confirmation(
            about: $closing,
            asked: \.askBeforeClosing,
            answer: Words.close,
            answerID: "confirm-close"
        ) { session in
            closeNow(session)
        }
        .joinSheet(isPresented: $adding)
        .onAppear { appeared(directory) }
        .onDisappear { tab?.letGo() }
        .onChange(of: tab?.ended == true) { _, ended in
            if ended { tabEnded() }
        }
    }

    /// A worktree's page of cards at the zoom: about the tab's card when it's on this page, else
    /// at the grid's own size; cut to the view. Zoomed out, a page taller than the view is
    /// dragged up and down, while a drag across goes on to the pages' scrolling.
    private func canvas(_ place: Directory.Place, size: CGSize) -> some View {
        let grid = overviewGrid(width: size.width)
        let zoom = zoom(of: place, in: size)
        let offset = offsets[place.id] ?? 0
        let room = grid.room(for: place.sessions.count, in: size.height)
        return ZStack(alignment: .topLeading) {
            Color.clear
            ForEach(Array(place.sessions.enumerated()), id: \.element.id) { at, session in
                OverviewCard(
                    session: session,
                    ringed: session.id == focus,
                    picture: grid.picture(at: at),
                    grid: grid,
                    zoom: zoom,
                    progress: progress,
                    tab: tab,
                    scheme: scheme,
                    insets: insets,
                    pageBottom: pageBottom,
                    viewport: viewport,
                    open: { open(session) },
                    close: { close(session) }
                )
            }
            .offset(y: -offset)
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
        .contentShape(.rect)
        .clipped()
        .simultaneousGesture(
            DragGesture(minimumDistance: 8)
                .onChanged { drag in
                    let along =
                        dragging
                        ?? (abs(drag.translation.height) > abs(drag.translation.width)
                            ? .page(from: offset) : .across)
                    dragging = along
                    guard case .page(let from) = along else { return }
                    offsets[place.id] = (from - drag.translation.height).clamped(to: 0...room)
                }
                .onEnded { drag in
                    defer { dragging = nil }
                    guard case .page(let from)? = dragging else { return }
                    let flung = from - drag.predictedEndTranslation.height
                    withAnimation(Zoom.settling()) {
                        offsets[place.id] = flung.clamped(to: 0...room)
                    }
                },
            isEnabled: progress == 1 && room > 0
        )
    }

    /// The zoom of `place`'s page in a view of `size`, about the tab's card; nil when the tab
    /// isn't on it.
    private func zoom(of place: Directory.Place, in size: CGSize) -> Zoom? {
        guard let at = place.sessions.firstIndex(where: { $0.id == focus }) else { return nil }
        let offset = offsets[place.id] ?? 0
        let grid = overviewGrid(width: size.width)
        return Zoom(
            page: CGRect(x: 0, y: offset, width: size.width, height: size.height),
            card: grid.picture(at: at),
            crop: grid.crop
        )
    }

    /// The grid across `width`, under the header.
    private func overviewGrid(width: CGFloat) -> OverviewGrid {
        OverviewGrid(width: width, top: insets.top, bottom: insets.bottom)
    }

    /// Shows `picked`'s page of the tab's worktree, or its first, as the host picker picks it.
    private func pick(_ picked: Device, in directory: Directory) {
        self.picked = picked.key
        let found = focus.flatMap(directory.place(of:))
        stand(
            on: directory.shown(picked: picked.key, current: found?.host.id)?.page(
                nil,
                current: found?.place.id
            )
        )
    }

    /// A pinch: closing on the page, `✕` takes `<`'s place, the overview's bottom comes, the space
    /// zooms out with the fingers and the keyboard goes; opening on a card of the overview, the
    /// bottom goes, that card becomes the tab and the space zooms in about it, `<` back once it's
    /// more page than overview. Let go, it settles on whichever side the pinch went far enough
    /// toward, carrying on as fast as the fingers went.
    private var pinching: some Gesture {
        MagnifyGesture(minimumScaleDelta: 0.02)
            .onChanged { pinch in
                if pinchStart == nil {
                    pinchStart = progress
                    if progress < 0.5 {
                        showClose(true)
                        heading = 1
                        tab?.putAway()
                        reveal()
                    } else {
                        heading = 0
                        focusCard(at: pinch.startLocation)
                    }
                }
                guard let start = pinchStart, let zoom = currentZoom() else { return }
                progress = zoom.progress(pinch: pinch.magnification, from: start)
                if start >= 0.5 { showClose(progress >= 0.5) }
            }
            .onEnded { pinch in
                let start = pinchStart ?? progress
                pinchStart = nil
                let speed = currentZoom()?.progressVelocity(pinch: pinch.velocity, from: start) ?? 0
                settle(at: Zoom.settles(pinch: pinch.magnification, from: start), speed: speed)
            }
    }

    /// The tab's session as the pool lists it now, with its host and its worktree; nil while
    /// there's no tab, or the pool lists it nowhere.
    private var focused: Directory.Found? {
        focus.flatMap(Directory(phone).place(of:))
    }

    /// The zoom about the tab's card on the page it's on.
    private func currentZoom() -> Zoom? {
        guard let focused else { return nil }
        return zoom(of: focused.place, in: viewport)
    }

    /// Scrolls the tab's page of cards, while it's up close, so its card stands clear of the
    /// overview's bottom once zoomed out; up close, the page fills the view wherever the cards are.
    private func reveal() {
        guard let found = focused,
            let at = found.place.sessions.firstIndex(where: { $0.id == focus })
        else { return }
        offsets[found.place.id] = overviewGrid(width: viewport.width)
            .offset(revealing: at, of: found.place.sessions.count, in: viewport.height)
    }

    /// Makes the card under `location`, on the page showing, the tab, as a pinch opens on it.
    private func focusCard(at location: CGPoint) {
        let directory = Directory(phone)
        let found = focus.flatMap(directory.place(of:))
        guard
            let shown = directory.shown(picked: picked, current: found?.host.id)?.page(
                position.viewID(type: String.self),
                current: found?.place.id
            )
        else { return }
        let under = overviewGrid(width: viewport.width)
            .card(at: location, of: shown.sessions.count, offset: offsets[shown.id] ?? 0)
        if let under { take(shown.sessions[under]) }
    }

    /// Settles the zoom on `target`, 0 the tab's page, 1 the overview, from moving at `speed`, its
    /// progress a second; the overview's bottom comes or goes at once. Arrived on a chat's card,
    /// its screen opens, and on a terminal's page `<` is back and the keyboard comes back. With no
    /// tab open, as once it was closed from its card, there's no page to settle on, and the home
    /// shows.
    private func settle(at target: CGFloat, speed: CGFloat = 0) {
        guard focused != nil || target == 1 else {
            navigator.home()
            return
        }
        if target == 1 {
            showClose(true)
            if progress < 0.5 {
                tab?.putAway()
                reveal()
            }
        }
        heading = target
        let away = target - progress
        withAnimation(Zoom.settling(velocity: away == 0 ? 0 : speed / away)) {
            progress = target
        } completion: {
            guard progress == 0 else { return }
            showClose(false)
            tab?.bringBack()
        }
    }

    /// Puts `✕` in `<`'s place, or `<` back, at once: the header's buttons don't morph into each
    /// other.
    private func showClose(_ shown: Bool) {
        guard shown != closeShown else { return }
        withTransaction(\.disablesAnimations, true) { closeShown = shown }
    }

    /// Opens `session` from the overview: it becomes the tab, and the space zooms in about it.
    private func open(_ session: Session) {
        take(session)
        settle(at: 0)
    }

    /// Switches to the worktree `place` from the header's list: its first session becomes the tab
    /// where the space stands, its page or its card.
    private func choose(_ place: Directory.Place) {
        guard let session = place.sessions.first, session.id != focus else { return }
        take(session)
        if progress == 0 { tab?.bringBack() }
    }

    /// Makes `session` the tab, the space standing on its worktree's page, and lets the one
    /// before go: a terminal's page is attached live, starting on the last screen it showed
    /// here; a chat's is followed.
    private func take(_ session: Session) {
        guard session.id != focus else { return }
        focus = session.id
        stand(on: Directory(phone).place(of: session.id)?.place)
        navigator.showing(session.id)
        tab?.letGo()
        switch session {
        case .terminal(let host, let terminal):
            let taken = TerminalTab(phone: phone, host: host, record: terminal.record)
            if progress > 0 { taken.input.putAway() }
            tab = .terminal(taken)
        case .chat(let host, let thread):
            tab = .chat(ChatTab(phone: phone, host: host, thread: thread.id, made: false))
        }
    }

    /// The tab was closed on its host, by any device: its page goes home, or the overview stays
    /// without it.
    private func tabEnded() {
        if progress == 0 {
            navigator.home()
        } else {
            tab = nil
        }
    }

    /// The space shows: it says which tab is the last used, and from the home's eye, rings it.
    private func appeared(_ directory: Directory) {
        if tab != nil {
            if let focus { navigator.showing(focus) }
            return
        }
        guard focus == nil else { return }
        let last = navigator.current.flatMap(directory.place(of:))?.session
        let first = directory.hosts.lazy.flatMap(\.places).first?.sessions.first
        if let chosen = last ?? first {
            progressAt(1) { take(chosen) }
        }
    }

    /// Stands the space on `place`'s page.
    private func stand(on place: Directory.Place?) {
        guard let place else { return }
        position.scrollTo(id: place.id)
    }

    /// Runs `change` as if zoomed to `at`, so a tab taken while zoomed out doesn't take the
    /// keyboard.
    private func progressAt(_ at: CGFloat, _ change: () -> Void) {
        progress = at
        change()
    }

    /// Closes the tab: a terminal asks first where the Mac asks, as its page does.
    private func closeFocus(_ session: Session) {
        if case .terminal(let terminal) = tab, case .terminal = session {
            Task { await terminal.askToClose() }
        } else {
            close(session)
        }
    }

    /// Closes `session`, asking first when the Mac would.
    private func close(_ session: Session) {
        if session.askBeforeClosing != nil {
            closing = session
        } else {
            closeNow(session)
        }
    }

    /// Closes `session` on every device: the tab's chat through its tab, whose page goes once
    /// the host has it closed, as a terminal's goes once its host says it ended.
    private func closeNow(_ session: Session) {
        if case .chat(let chat) = tab, session.id == focus {
            Task { await chat.close() }
        } else {
            Task { failure = await phone.perform(session.closeRequest) }
        }
    }

    /// A new session of `kind` in `worktree`, opened.
    private func make(_ kind: SessionKind, in worktree: Worktree?) {
        guard let worktree else { return }
        Task {
            failure =
                switch kind {
                case .terminal: await navigator.makeTerminal(in: worktree)
                case .chat: await navigator.makeChat(in: worktree)
                }
        }
    }
}
