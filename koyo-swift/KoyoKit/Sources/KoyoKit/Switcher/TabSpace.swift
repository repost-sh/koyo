import SwiftUI

/// A terminal's page and the overview of its host's tabs as one space at two zooms (`Zoom`): the
/// tab's page is its card seen up close, and a pinch only changes the zoom, the whole grid scaling
/// about the tab's card with its neighbours around it, the page's own live drawing shrinking into
/// the card with nothing swapped. Pinched shut past its threshold, or from the home's eye, it
/// settles on the overview: a page of cards two by two for each of the host's worktrees with
/// sessions open, the tab ringed white, the host, the worktree's name and a dot a page at the
/// bottom. A card pinched open or touched, or `✕`, settles on that tab's page; a chat's opens its
/// screen. Less than the threshold springs back, and a pinch past either end gives, less and less,
/// then springs back, carrying on as fast as the fingers went. The space is the whole screen: the
/// header is shared, floats over it and never moves, only `<` turning into `✕` while the space
/// isn't at rest on the page; the overview's bottom and its black canvas come as a pinch closes
/// and go as one opens, at once, not with the zoom. The overview is drawn in the dark appearance
/// whatever the system's, as its header is and Rex's overview is; a page reads light or dark on
/// its terminal's ground.
struct TabSpace: View {
    enum Entry: Hashable {
        /// A terminal's page, up close.
        case page(DeviceKey, TerminalRecord)
        /// The overview, ringed on the last tab used.
        case overview
    }

    let phone: Phone
    let scanner: any CodeScanner
    @State private var progress: CGFloat
    /// Where a pinch in flight began.
    @State private var pinchStart: CGFloat?
    @State private var focus: SessionID?
    @State private var tab: TerminalTab?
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

    /// Which way a drag of the overview goes, as it set out: up and down the page, from how far
    /// it was dragged up, or across, which the pages' own scrolling takes.
    private enum Dragging {
        case page(from: CGFloat)
        case across
    }

    /// How the zoom settles once let go, at `velocity`, its share of the way to go a second:
    /// critically damped, in about 0.4 s.
    private static func settling(velocity: CGFloat = 0) -> Animation {
        .interpolatingSpring(duration: 0.4, bounce: 0, initialVelocity: velocity)
    }

    /// How the overview's bottom and canvas come, and go, as `heading` changes: only they, so
    /// nothing else, the header least, animates with them.
    private static let coming = Animation.easeOut(duration: 0.05)
    private static let going = Animation.easeOut(duration: 0.18)

    init(phone: Phone, scanner: any CodeScanner, entry: Entry) {
        self.phone = phone
        self.scanner = scanner
        switch entry {
        case .page(let host, let record):
            let focus = SessionID.terminal(TerminalKey(host: host, terminal: record.handle))
            _progress = State(initialValue: 0)
            _heading = State(initialValue: 0)
            _closeShown = State(initialValue: false)
            _focus = State(initialValue: focus)
            _tab = State(initialValue: TerminalTab(phone: phone, host: host, record: record))
            _position = State(
                initialValue: Self.position(of: Directory(phone).place(of: focus)?.place)
            )
        case .overview:
            _progress = State(initialValue: 1)
            _heading = State(initialValue: 1)
            _closeShown = State(initialValue: true)
            _position = State(initialValue: Self.position(of: nil))
        }
    }

    var body: some View {
        let directory = Directory(phone)
        let found = focus.flatMap(directory.place(of:))
        let host = directory.shown(picked: picked, current: found?.host.id)
        let places = host?.places ?? []
        let shown = host?.page(position.viewID(type: String.self), current: found?.place.id)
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
                    .scrollEdgeEffectHidden(true, for: .all)
                    .overlay {
                        if places.isEmpty, progress == 1 {
                            Text(Words.noSessions).foregroundStyle(Palette.muted)
                        }
                    }
                    .overlay(alignment: .bottom) {
                        if let host {
                            bottom(directory: directory, host: host, places: places, shown: shown)
                                .padding(.bottom, insets.bottom)
                                .opacity(heading)
                                .animation(heading == 1 ? Self.coming : Self.going, value: heading)
                                .allowsHitTesting(progress == 1)
                        }
                    }
                    .overlay(alignment: .top) {
                        if let failure, let device = host?.device {
                            Text(Words.failed(failure, host: device))
                                .banner()
                                .padding(.top, insets.top)
                        }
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
                (tab?.background.color ?? Palette.canvas).opacity(1 - heading)
            }
            .animation(heading == 1 ? Self.coming : Self.going, value: heading)
            .environment(\.colorScheme, .dark)
            .ignoresSafeArea()
        }
        .simultaneousGesture(pinching(found: found))
        .accessibilityAction(named: Words.allSessions) { settle(at: 1) }
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackgroundVisibility(.hidden, for: .navigationBar)
        .toolbarColorScheme(
            progress < 0.5 && tab?.background.isDark == false ? .light : .dark,
            for: .navigationBar
        )
        .navigationBarBackButtonHidden(closeShown)
        .toolbar { header(found: found) }
        .confirmationDialog(
            closing?.askBeforeClosing?.question ?? "",
            isPresented: Binding(get: { closing != nil }, set: { if !$0 { closing = nil } }),
            titleVisibility: .visible,
            presenting: closing
        ) { session in
            Button(Words.close, role: .destructive) {
                Task { failure = await phone.close(session) }
            }
        } message: { session in
            Text(session.askBeforeClosing?.detail ?? "")
        }
        .sheet(isPresented: $adding) {
            JoinView(phone: phone, scanner: scanner) { adding = false }
        }
        .onAppear { appeared(directory) }
        .onDisappear { tab?.session.detach() }
    }

    /// A worktree's page of cards at the zoom: about the tab's card when it's on this page, else
    /// at the grid's own size; cut to the view. Zoomed out, a page taller than the view is
    /// dragged up and down, while a drag across goes on to the pages' scrolling.
    private func canvas(_ place: Directory.Place, size: CGSize) -> some View {
        let grid = overviewGrid(width: size.width)
        let zoom = zoom(of: place, in: size)
        let offset = offsets[place.id] ?? 0
        let room = max(0, grid.height(of: place.sessions.count) - size.height)
        return ZStack(alignment: .topLeading) {
            Color.clear
            ForEach(Array(place.sessions.enumerated()), id: \.element.id) { at, session in
                card(session, picture: grid.picture(at: at), grid: grid, zoom: zoom)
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
                    offsets[place.id] = min(room, max(0, from - drag.translation.height))
                }
                .onEnded { drag in
                    defer { dragging = nil }
                    guard case .page(let from)? = dragging else { return }
                    let flung = from - drag.predictedEndTranslation.height
                    withAnimation(Self.settling()) { offsets[place.id] = min(room, max(0, flung)) }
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

    /// A card at the zoom: its picture, the tab's being its live page; the tab's outline, grey
    /// while it's large and brightening into the white ring as it shrinks, the others' none; and
    /// its caption under it, at the grid's scale. Zoomed out, it opens its session at a touch.
    private func card(
        _ session: Session,
        picture: CGRect,
        grid: OverviewGrid,
        zoom: Zoom?
    ) -> some View {
        let ringed = session.id == focus
        let scale = zoom?.scale(progress) ?? 1
        let frame =
            zoom.map { ringed ? $0.focus(progress) : $0.place(picture, at: progress) } ?? picture
        let corners = Metrics.Overview.corners * scale * (ringed ? min(1, progress / 0.12) : 1)
        return ZStack(alignment: .topLeading) {
            content(
                session,
                ringed: ringed,
                picture: picture,
                frame: frame,
                zoom: zoom,
                scale: scale
            )
            .clipShape(.rect(cornerRadius: corners, style: .continuous))
            .overlay {
                if ringed {
                    let ring = Zoom.ring(at: progress)
                    let out = (Metrics.Overview.ringGap + Metrics.Overview.ring) * ring
                    RoundedRectangle(cornerRadius: corners + out, style: .continuous)
                        .strokeBorder(
                            .white.opacity(0.35 + 0.65 * ring),
                            lineWidth: 0.75 + (Metrics.Overview.ring - 0.75) * ring
                        )
                        .padding(-out)
                        .opacity(progress > 0 ? 1 : 0)
                }
            }
            .overlay {
                if progress == 1 {
                    Button {
                        open(session)
                    } label: {
                        Color.clear.contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(session.title)
                    .accessibilityAddTraits(ringed ? .isSelected : [])
                    .accessibilityIdentifier("card-\(session.accessibilityID)")
                    .contextMenu {
                        Button(session.closing, systemImage: "xmark", role: .destructive) {
                            close(session)
                        }
                    }
                }
            }
            .frame(width: frame.width, height: frame.height, alignment: .topLeading)
            .offset(x: frame.minX, y: frame.minY)
            caption(session, ringed: ringed)
                .frame(
                    width: grid.cardWidth - Metrics.Overview.captionInset.width,
                    alignment: .leading
                )
                .scaleEffect(scale, anchor: .topLeading)
                .offset(
                    x: frame.minX + Metrics.Overview.captionInset.width * scale,
                    y: frame.maxY + Metrics.Overview.captionInset.height * scale
                )
                .opacity(Zoom.caption(ringed: ringed, at: progress))
                .accessibilityHidden(true)
        }
    }

    /// What a card shows at the zoom: the tab's live page, drawn at the page's size and scaled into
    /// the card, from its top on the page to the grid's crop in the overview, its `+` kept at the
    /// card's bottom and fading as it shrinks; or another session's picture at the grid's scale,
    /// from the grid's crop.
    @ViewBuilder
    private func content(
        _ session: Session,
        ringed: Bool,
        picture: CGRect,
        frame: CGRect,
        zoom: Zoom?,
        scale: CGFloat
    ) -> some View {
        if ringed, let tab, let zoom, case .terminal = session {
            let shrink = frame.width / zoom.page.width
            let crop = zoom.crop(progress)
            TerminalPage(
                phone: phone,
                tab: tab,
                title: session.title,
                worktree: Directory(phone).place(of: session.id)?.place.worktree,
                insets: EdgeInsets(top: insets.top, leading: 0, bottom: pageBottom, trailing: 0),
                lift: max(0, zoom.page.height - crop - frame.height / shrink),
                strip: Zoom.strip(at: progress)
            )
            .frame(width: zoom.page.width, height: zoom.page.height)
            .offset(y: -crop)
            .scaleEffect(shrink, anchor: .topLeading)
            .frame(width: frame.width, height: frame.height, alignment: .topLeading)
            .allowsHitTesting(progress == 0)
        } else {
            let page = zoom?.page.size ?? viewport
            CardPreview(session: session, screen: screen(of: session), page: page, top: insets.top)
                .offset(y: -overviewGrid(width: page.width).crop)
                .scaleEffect(page.width > 0 ? frame.width / page.width : 1, anchor: .topLeading)
                .frame(width: frame.width, height: frame.height, alignment: .topLeading)
                .accessibilityHidden(true)
        }
    }

    /// A card's caption: its badge, and its title, bright and bold when ringed, a little quieter
    /// and regular when not.
    private func caption(_ session: Session, ringed: Bool) -> some View {
        HStack(spacing: Metrics.Overview.captionGap) {
            SessionBadge(kind: session.badge, size: Metrics.Overview.captionBadge)
            FittedTitle(
                title: session.title,
                place: session.place,
                titleStyle: ringed ? AnyShapeStyle(.primary) : AnyShapeStyle(Palette.caption)
            )
            .font(
                .system(size: Metrics.Overview.captionFont, weight: ringed ? .semibold : .regular)
            )
            Spacer(minLength: 0)
        }
    }

    /// The header both zooms share: `✕` in `<`'s place while zoomed out, the tab's badge, title
    /// and worktree, and its menu.
    @ToolbarContentBuilder
    private func header(
        found: (host: Directory.Host, place: Directory.Place, session: Session)?
    ) -> some ToolbarContent {
        if closeShown {
            ToolbarItem(placement: .topBarLeading) {
                Button(Words.close, systemImage: "xmark") { settle(at: 0) }
                    .accessibilityIdentifier("close-switcher")
            }
        }
        SessionToolbar(
            width: max(0, viewport.width - Metrics.Page.headerLeading - Metrics.Page.headerTrailing)
        ) {
            if let found {
                SessionHeader(session: found.session, host: found.host, place: found.place) {
                    chosen in
                    choose(chosen)
                } overview: {
                    settle(at: 1)
                }
            }
        } actions: {
            Section {
                Button(Words.newTab, systemImage: "plus") {
                    make(.terminal, in: found?.place.worktree)
                }
                Button(Words.makeChat, systemImage: "bubble.left") {
                    make(.chat, in: found?.place.worktree)
                }
            }
            .disabled(found == nil)
            if let found {
                Section {
                    Button(found.session.closing, systemImage: "xmark") {
                        closeFocus(found.session)
                    }
                }
            }
            Section {
                Button(Words.settings, systemImage: "gear") { navigator.settings = true }
            }
        }
    }

    /// The overview's bottom: the host, the page's worktree, and a dot for each page.
    private func bottom(
        directory: Directory,
        host: Directory.Host,
        places: [Directory.Place],
        shown: Directory.Place?
    ) -> some View {
        VStack(spacing: 0) {
            HostPicker(hosts: directory.hosts.map(\.device), shown: host.device) { picked in
                self.picked = picked.key
                let found = focus.flatMap(directory.place(of:))
                stand(
                    on: directory.shown(picked: picked.key, current: found?.host.id)?.page(
                        nil,
                        current: found?.place.id
                    )
                )
            } add: {
                adding = true
            }
            if let shown {
                Text(shown.name)
                    .font(Metrics.Overview.worktree)
                    .padding(.top, Metrics.Overview.worktreeTop)
                    .accessibilityIdentifier("switcher-worktree")
            }
            PageDots(count: places.count, at: places.firstIndex { $0.id == shown?.id } ?? 0)
                .padding(.top, Metrics.Overview.dotTop)
        }
        .padding(.bottom, Metrics.Overview.chromeBottom)
    }

    /// A pinch: closing on the page, `✕` takes `<`'s place, the overview's bottom comes, the space
    /// zooms out with the fingers and the keyboard goes; opening on a card of the overview, the
    /// bottom goes, that card becomes the tab and the space zooms in about it, `<` back once it's
    /// more page than overview. Let go, it settles on whichever side the pinch went far enough
    /// toward, carrying on as fast as the fingers went.
    private func pinching(
        found: (host: Directory.Host, place: Directory.Place, session: Session)?
    ) -> some Gesture {
        MagnifyGesture(minimumScaleDelta: 0.02)
            .onChanged { pinch in
                if pinchStart == nil {
                    pinchStart = progress
                    if progress < 0.5 {
                        showClose(true)
                        heading = 1
                        tab?.input.putAway()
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

    /// The zoom about the tab's card on the page it's on.
    private func currentZoom() -> Zoom? {
        guard let found = focus.flatMap(Directory(phone).place(of:)) else { return nil }
        return zoom(of: found.place, in: viewport)
    }

    /// Scrolls the tab's page of cards, while it's up close, so its card stands clear of the
    /// overview's bottom once zoomed out; up close, the page fills the view wherever the cards are.
    private func reveal() {
        guard let found = focus.flatMap(Directory(phone).place(of:)),
            let at = found.place.sessions.firstIndex(where: { $0.id == focus })
        else { return }
        let grid = overviewGrid(width: viewport.width)
        let room = max(0, grid.height(of: found.place.sessions.count) - viewport.height)
        let card = grid.picture(at: at)
        let needed =
            card.maxY + Metrics.Overview.caption
            - (viewport.height - insets.bottom - Metrics.Overview.bottom)
        offsets[found.place.id] = min(room, max(0, needed))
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
        let grid = overviewGrid(width: viewport.width)
        let offset = offsets[shown.id] ?? 0
        let under = shown.sessions.indices.first { at in
            grid.picture(at: at).offsetBy(dx: 0, dy: -offset).insetBy(
                dx: 0,
                dy: -Metrics.Overview.caption / 2
            ).contains(location)
        }
        if let under { take(shown.sessions[under]) }
    }

    /// Settles the zoom on `target`, 0 the tab's page, 1 the overview, from moving at `speed`, its
    /// progress a second; the overview's bottom comes or goes at once. Arrived on a chat's card,
    /// its screen opens, and on a terminal's page `<` is back and the keyboard comes back. With no
    /// tab open, as once it was closed from its card, there's no page to settle on, and the home
    /// shows.
    private func settle(at target: CGFloat, speed: CGFloat = 0) {
        guard focus.flatMap(Directory(phone).place(of:)) != nil || target == 1 else {
            navigator.home()
            return
        }
        if target == 1 {
            showClose(true)
            if progress < 0.5 {
                tab?.input.putAway()
                reveal()
            }
        }
        heading = target
        let away = target - progress
        withAnimation(Self.settling(velocity: away == 0 ? 0 : speed / away)) {
            progress = target
        } completion: {
            guard progress == 0 else { return }
            showClose(false)
            switch focus.flatMap(Directory(phone).place(of:))?.session {
            case .chat(let host, let thread)?:
                navigator.open(
                    .chat(host, ChatRef(id: thread.id, title: thread.title, made: false))
                )
            case .terminal?, nil:
                tab?.input.bringBack()
            }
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
    /// where the space stands, a terminal's page or its card; a chat's screen opens.
    private func choose(_ place: Directory.Place) {
        guard let session = place.sessions.first, session.id != focus else { return }
        switch session {
        case .terminal:
            take(session)
            if progress == 0 { tab?.input.bringBack() }
        case .chat:
            navigator.open(session.route)
        }
    }

    /// Makes `session` the tab, the space standing on its worktree's page: a terminal's page is
    /// attached live, starting on the last screen it showed here, and the one before is let go.
    private func take(_ session: Session) {
        guard session.id != focus else { return }
        focus = session.id
        stand(on: Directory(phone).place(of: session.id)?.place)
        navigator.showing(session.id)
        tab?.session.detach()
        guard case .terminal(let host, let terminal) = session else {
            tab = nil
            return
        }
        let taken = TerminalTab(phone: phone, host: host, record: terminal.record)
        if progress > 0 { taken.input.putAway() }
        follow(taken)
        tab = taken
    }

    /// What the tab tells the space: closed on its host, by any device, its page goes home, or the
    /// overview stays without it.
    private func follow(_ tab: TerminalTab) {
        tab.session.ended = { [weak tab] in
            guard let tab, tab === self.tab else { return }
            if progress == 0 {
                navigator.home()
            } else {
                self.tab = nil
            }
        }
    }

    /// The space shows: it says which tab is the last used, and from the home's eye, rings it.
    private func appeared(_ directory: Directory) {
        if let tab {
            follow(tab)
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

    /// A scroll position standing on `place`'s page, or on none until there's one.
    private static func position(of place: Directory.Place?) -> ScrollPosition {
        place.map { ScrollPosition(id: $0.id) } ?? ScrollPosition(idType: String.self)
    }

    /// Runs `change` as if zoomed to `at`, so a tab taken while zoomed out doesn't take the
    /// keyboard.
    private func progressAt(_ at: CGFloat, _ change: () -> Void) {
        progress = at
        change()
    }

    /// The last screen `session` showed on this phone, for a terminal attached here before.
    private func screen(of session: Session) -> TerminalFrame? {
        guard case .terminal(let host, let terminal) = session else { return nil }
        return phone.screens[TerminalKey(host: host, terminal: terminal.record.handle)]
    }

    /// Closes the tab: a terminal asks first where the Mac asks, as its page does.
    private func closeFocus(_ session: Session) {
        if let tab, case .terminal = session {
            Task { await tab.askToClose() }
        } else {
            close(session)
        }
    }

    /// Closes `session`, asking first when the Mac would.
    private func close(_ session: Session) {
        if session.askBeforeClosing != nil {
            closing = session
        } else {
            Task { failure = await phone.close(session) }
        }
    }

    private enum Kind { case terminal, chat }

    /// A new session of `kind` in `worktree`, opened.
    private func make(_ kind: Kind, in worktree: Worktree?) {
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
