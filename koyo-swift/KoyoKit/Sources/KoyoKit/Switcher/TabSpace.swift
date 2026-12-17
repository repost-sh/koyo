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
/// repository. Shut once more, the page shrinks into its card on the deck (`SpaceLevels`), from
/// which a card touched or pinched open zooms back, and a touch off the cards closes. A card opened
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
    @AppStorage(Preferences.homeDisplay) private var display: HomeDisplay
    @Environment(Navigator.self) private var navigator
    /// The system's appearance, which a chat's page is drawn in.
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let directory = covered ? nil : space.directory
        let repos = directory?.paged ?? []
        let found =
            (!covered && !space.zoomedOut) ? directory.flatMap(space.focusedPlace(in:)) : nil
        let shown = directory.flatMap { space.page(in: $0, repos: repos, focused: found) }
        ZStack(alignment: .bottom) {
            GeometryReader { screen in
                GeometryReader { safe in
                    GeometryReader { whole in
                        Color.clear
                            .allowsHitTesting(false)
                            .onChange(of: whole.size, initial: true) { _, now in
                                if now.width > 0, now.height > 0, space.viewport != now {
                                    space.viewport = now
                                }
                            }
                            .onChange(of: safe.safeAreaInsets.bottom, initial: true) { _, now in
                                if space.pageBottom != now {
                                    space.pageBottom = now
                                    space.updateKeyboardUp()
                                }
                            }
                        if !covered {
                            ZStack(alignment: .topLeading) {
                                if let outgoing = space.outgoingSlide {
                                    OutgoingSlide(snapshot: outgoing, motion: space.motion)
                                        .frame(width: whole.size.width, height: whole.size.height)
                                        .allowsHitTesting(false)
                                }
                                levels(repos, shown: shown?.id, size: whole.size)
                                    .modifier(
                                        SpaceSlide(
                                            motion: space.motion,
                                            active: space.outgoingSlide != nil
                                        )
                                    )
                            }
                        }
                    }
                    .ignoresSafeArea()
                }
                .ignoresSafeArea(.keyboard)
                .onAppear {
                    space.motion.bottom = screen.safeAreaInsets.bottom
                    space.updateKeyboardUp()
                }
                .onChange(of: screen.safeAreaInsets.bottom) { _, now in
                    space.motion.bottom = now
                    space.updateKeyboardUp()
                }
            }
            if !covered {
                topStatusBlur
                bottomChrome(repos: repos, shown: shown)
            }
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
        .background {
            SpacePinch(space: space, enabled: !covered, display: $display)
                .equatable()
                .ignoresSafeArea()
            SpaceTransitionDriver(space: space)
        }
        .accessibilityAction(named: Words.allSessions) { space.settle(at: 1) }
        .navigationBarTitleDisplayMode(.inline)
        .toolbarVisibility(space.zoomedOut ? .hidden : .visible, for: .navigationBar)
        .toolbarBackgroundVisibility(.hidden, for: .navigationBar)
        .toolbarColorScheme(
            space.tab?.isDark(in: scheme) == false ? .light : .dark,
            for: .navigationBar
        )
        .toolbar { toolbar(repos, found: found) }
        .confirmation(
            about: $closing,
            asked: \.askBeforeClosing,
            answer: Words.close,
            answerID: "confirm-close"
        ) { session in
            space.closeNow(session)
        }
        .onPreferenceChange(ComposerRoom.self) { room in space.composer = room }
        .onChange(of: covered, initial: true) { _, isCovered in
            if !isCovered { space.stand(on: space.page) }
        }
        .onChange(of: space.arriving, initial: true) { _, route in
            if let route { space.openUpClose(route, covered: covered) }
        }
        .onChange(of: navigator.host) { _, _ in space.stand(on: space.page) }
        .onChange(of: space.heading, initial: true) { _, now in navigator.upClose = now == 0 }
        .onChange(of: space.tab?.ended == true) { _, ended in
            if ended { space.tabEnded(display: display) }
        }
    }

    /// The levels in a view of `size`, and the banner of what failed over them.
    private func levels(
        _ repos: [Directory.Repo],
        shown: Project.Key?,
        size: CGSize
    ) -> some View {
        SpaceLevels(
            space: space,
            repos: repos,
            shown: shown,
            size: size,
            failures: failures,
            made: made,
            close: close
        )
        .contentShape(.rect)
        .simultaneousGesture(
            TapGesture().onEnded { navigator.blurSearch() },
            isEnabled: navigator.searching && space.settled == .repo
        )
        .overlay(alignment: .top) {
            FailureBanner(failure: space.failure, host: space.focused?.place.host)
                .padding(.top, space.status + (space.zoomedOut ? 0 : Metrics.Header.height))
        }
    }

    /// Always-present top status-bar blur for the overview grid, fading out with the deck and
    /// when zooming up close into a session.
    private var topStatusBlur: some View {
        let away = space.upClose || space.deckAtRest
        return SystemBarBlur(active: !away)
            .ignoresSafeArea()
            .modifier(DeckFade(motion: space.motion))
            .opacity(space.heading)
            .animation(space.heading == 1 ? Zoom.coming : Zoom.going, value: space.heading)
    }

    /// The overview's bottom and the home's bar over the always-present bottom blur, rising with
    /// the keyboard while searching and resting at the screen's foot otherwise so a session's
    /// keyboard leaving doesn't move it.
    private func bottomChrome(repos: [Directory.Repo], shown: Directory.Repo?) -> some View {
        let away = space.upClose || space.deckAtRest
        let bottomInset = navigator.searching ? space.motion.bottom : space.pageBottom
        return SpaceBottom(
            repos: repos,
            shown: shown,
            motion: space.motion,
            bottomInset: bottomInset,
            away: away,
            onHeight: { height in
                if !navigator.searching, space.bottomBar != height { space.bottomBar = height }
            }
        )
        .opacity(space.heading)
        .animation(space.heading == 1 ? Zoom.coming : Zoom.going, value: space.heading)
        .allowsHitTesting(space.settled == .repo)
        .accessibilityHidden(space.heading < 1 || space.deckShown)
    }

    /// The header up close: the tab's session, a button back to the home before it; zoomed out,
    /// none.
    private func toolbar(_ repos: [Directory.Repo], found: Directory.Found?) -> some ToolbarContent
    {
        SwitcherToolbar(
            found: found,
            repos: repos,
            shown: !space.zoomedOut,
            width: Metrics.Page.headerWidth(for: space.viewport.width),
            back: { space.back(to: display) },
            overview: { space.settle(at: 1) },
            choose: space.choose,
            make: space.make,
            closeTab: { session in space.closeFocus(session, close: close) },
            stop: space.tab?.stop
        )
    }

    /// Closes `session`, asking first when the Mac would.
    private func close(_ session: Session) {
        if session.askBeforeClosing != nil { closing = session } else { space.closeNow(session) }
    }
}
