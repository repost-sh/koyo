import KoyoPhone
import KoyoWire
import SwiftUI

/// The home's overview, a session up close and the deck of every repository as one space at three
/// zooms (`SpaceLevel`), standing as `space` has it: the one place a session opens, from a card or
/// from the list. A session's page is its card seen up close: a pinch only changes the zoom
/// (`Zoom`), the page of cards scaling about the tab's card as one transform, the page's own live
/// drawing shrinking into the card with nothing swapped, laid out again or redrawn on the way. The
/// overview is a page a repository with sessions open among those the home keeps (`Navigator`),
/// headed by its name and each worktree's as the home's list heads them (`RepoPager`), the tab
/// ringed, the repository and the dots over the home's bar at the bottom; swiped across, the next
/// repository. Shut once more, the page shrinks into its card on the deck (`RepoDeck`), from which
/// a card touched or pinched open zooms back, and a touch off the cards closes. A card opened
/// settles on its page; a page pinched shut lands on the overview, the home's own, whatever showed
/// before. Less than a threshold springs back, carrying on as fast as the fingers went. Up close,
/// iOS's navigation bar heads the session, its leading button back to the home as it shows, the
/// list or the overview; zoomed out there's no bar, as the list has none. The overview and the
/// deck are drawn in the system's appearance; a terminal's page reads on its ground. Up close at
/// rest, only the tab's page is drawn, and nothing while the list covers it.
struct TabSpace: View {
    let space: Space
    /// Whether the home's list covers it.
    let covered: Bool
    /// What asking each host something last failed with, in the phone's words; and what's told
    /// what making a session on a host came to.
    let failures: [DeviceKey: String]
    let made: (DeviceKey, PhoneFailure?) -> Void
    @State private var closing: Session?
    /// Whether a pinch is under way, as the system has it, which goes back as it ends or is taken
    /// away.
    @GestureState private var pinchingNow = false
    @AppStorage(Preferences.homeDisplay) private var display: HomeDisplay
    @Environment(Navigator.self) private var navigator
    /// The system's appearance, which a chat's page is drawn in.
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let repos = space.directory.paged
        let shown = space.page
        GeometryReader { screen in
            GeometryReader { safe in
                GeometryReader { whole in
                    if !covered {
                        levels(repos, shown: shown, size: whole.size, bottom: safe.safeAreaInsets)
                    }
                }
                .ignoresSafeArea()
            }
            .ignoresSafeArea(.keyboard)
            .onAppear { space.motion.bottom = screen.safeAreaInsets.bottom }
            .onChange(of: screen.safeAreaInsets.bottom) { _, now in space.motion.bottom = now }
        }
        .background {
            ZStack {
                Palette.canvas
                (space.tab?.ground ?? Palette.canvas)
                    .opacity(1 - space.heading)
                    .environment(
                        \.colorScheme,
                        space.tab?.isDark(in: scheme) == false ? .light : .dark
                    )
            }
            .animation(space.heading == 1 ? Zoom.coming : Zoom.going, value: space.heading)
            .ignoresSafeArea()
        }
        .highPriorityGesture(pinching, isEnabled: !covered)
        .onChange(of: pinchingNow) { _, now in
            if !now { space.pinchTakenAway() }
        }
        .accessibilityAction(named: Words.allSessions) { space.settle(at: 1) }
        .navigationBarTitleDisplayMode(.inline)
        .toolbarVisibility(space.zoomedOut ? .hidden : .visible, for: .navigationBar)
        .toolbarBackgroundVisibility(
            space.heading == 0 && space.tab?.scrollsUnderHeader == true ? .automatic : .hidden,
            for: .navigationBar
        )
        .toolbarColorScheme(
            space.tab?.isDark(in: scheme) == false ? .light : .dark,
            for: .navigationBar
        )
        .toolbar { toolbar(repos) }
        .confirmation(
            about: $closing,
            asked: \.askBeforeClosing,
            answer: Words.close,
            answerID: "confirm-close"
        ) { session in
            space.closeNow(session)
        }
        .onPreferenceChange(ComposerRoom.self) { room in space.composer = room }
        .onAppear { space.stand(on: shown) }
        .onChange(of: navigator.opening, initial: true) { _, route in
            if let route { space.openUpClose(route, covered: covered) }
        }
        .onChange(of: navigator.host) { _, _ in space.stand(on: space.page) }
        .onChange(of: space.heading, initial: true) { _, now in navigator.upClose = now == 0 }
        .onChange(of: space.tab?.ended == true) { _, ended in
            if ended { space.tabEnded(display: display) }
        }
    }

    /// The levels in a view of `size`, whose safe area, the keyboard left out, is `bottom`; the
    /// overview's bottom under them, and the banner of what failed over them.
    private func levels(
        _ repos: [Directory.Repo],
        shown: Directory.Repo?,
        size: CGSize,
        bottom: EdgeInsets
    ) -> some View {
        SpaceLevels(
            space: space,
            repos: repos,
            size: size,
            failures: failures,
            made: made,
            close: close
        )
        .overlay(alignment: .bottom) {
            SpaceBottom(
                repos: repos,
                shown: shown,
                motion: space.motion,
                away: space.upClose || space.deckAtRest
            )
            .padding(.bottom, bottom.bottom)
            .onGeometryChange(for: CGFloat.self, of: \.size.height) { space.chrome = $0 }
            .opacity(space.heading)
            .animation(space.heading == 1 ? Zoom.coming : Zoom.going, value: space.heading)
            .allowsHitTesting(space.settled == .repo)
            .accessibilityHidden(space.heading < 1 || space.deckShown)
        }
        .overlay(alignment: .top) {
            FailureBanner(failure: space.failure, host: space.focused?.place.host)
                .padding(.top, space.status + (space.zoomedOut ? 0 : Metrics.Header.height))
        }
        .onAppear {
            space.viewport = size
            space.pageBottom = bottom.bottom
        }
        .onChange(of: size) { _, now in space.viewport = now }
        .onChange(of: bottom.bottom) { _, now in space.pageBottom = now }
    }

    /// The header up close: the tab's session, a button back to the home before it; zoomed out,
    /// none.
    private func toolbar(_ repos: [Directory.Repo]) -> some ToolbarContent {
        SwitcherToolbar(
            found: space.focus.flatMap(Directory(space.phone).place(of:)),
            repos: repos,
            shown: !space.zoomedOut,
            width: max(
                0,
                space.viewport.width - Metrics.Page.headerLeading - Metrics.Page.headerTrailing
            ),
            back: { space.back(to: display) },
            overview: { space.settle(at: 1) },
            choose: space.choose,
            make: space.make,
            closeTab: { session in space.closeFocus(session, close: close) },
            stop: space.tab?.stop
        )
    }

    /// A pinch, which `Space` follows (`Space.begin`), from where it began on the screen, under the
    /// status bar's bottom here; one that leaves the tab's page lands on the home's overview. It
    /// goes before what its fingers touch, so a pinch over the overview's cards or the deck's opens
    /// none of them as its fingers lift.
    private var pinching: some Gesture {
        MagnifyGesture(minimumScaleDelta: 0.02)
            .updating($pinchingNow) { _, now, _ in now = true }
            .onChanged { pinch in
                if space.pinch == nil {
                    let start = CGPoint(
                        x: pinch.startLocation.x,
                        y: pinch.startLocation.y + space.status
                    )
                    if space.begin(at: start, opening: pinch.magnification > 1) {
                        display = .overview
                    }
                }
                space.change(to: pinch.magnification)
            }
            .onEnded { pinch in
                space.end(at: pinch.magnification, velocity: pinch.velocity)
            }
    }

    /// Closes `session`, asking first when the Mac would.
    private func close(_ session: Session) {
        if session.askBeforeClosing != nil { closing = session } else { space.closeNow(session) }
    }
}
