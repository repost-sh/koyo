import CoreGraphics
import Foundation
import SwiftUI
import Testing

@testable import KoyoKit
@testable import KoyoPhone
@testable import KoyoWire

/// The space's three zooms: a repository's page of cards, each worktree a section of them two by
/// two under its name, as the home's list heads it; the zoom between the tab's page and the page
/// of cards as one transform about the tab's card, following a pinch and giving past either end;
/// the deck of every repository, laid out as iOS's app switcher lays out its apps, and the page
/// zooming into its card; and where a pinch settles, one level out or in.
struct ZoomTests {
    private let grid = OverviewGrid(width: 402, top: 111, bottom: 34, page: 116, sections: [6])
    private var zoom: Zoom {
        Zoom(
            page: CGRect(x: 0, y: 0, width: 402, height: 874),
            card: grid.picture(at: 0),
            crop: grid.crop
        )
    }

    @Test func cardsSitTwoByTwoUnderTheirWorktreesNameAtRexsMeasures() {
        let width = (402 - 2 * Metrics.Overview.side - Metrics.Overview.gap) / 2
        #expect(abs(grid.cardWidth - width) < 0.001)
        #expect(abs(grid.cardHeight - width / Metrics.Overview.aspect) < 0.001)
        #expect(
            grid.header(of: 0)
                == CGRect(
                    x: Metrics.Home.side,
                    y: 111,
                    width: 402 - 2 * Metrics.Home.side,
                    height: 40
                )
        )
        let first = 111 + Metrics.Home.worktreeRow + Metrics.Home.worktreeGap
        #expect(grid.picture(at: 0).origin == CGPoint(x: Metrics.Overview.side, y: first))
        #expect(
            abs(grid.picture(at: 1).minX - (Metrics.Overview.side + width + Metrics.Overview.gap))
                < 0.001
        )
        #expect(grid.picture(at: 1).minY == grid.picture(at: 0).minY)
        #expect(
            abs(grid.picture(at: 2).minY - (first + grid.cardHeight + Metrics.Overview.caption))
                < 0.001
        )
        let three = OverviewGrid(width: 402, top: 111, bottom: 34, page: 116, sections: [3])
        let captions =
            first + grid.cardHeight + Metrics.Overview.caption + grid.cardHeight
            + Metrics.Overview.captionBand
        #expect(abs(three.height - (captions + Metrics.Overview.bottomGap + 34)) < 0.001)
    }

    @Test func eachWorktreesNameStandsAsFarFromTheCaptionsAboveAsFromItsCards() {
        let page = OverviewGrid(width: 402, top: 111, bottom: 34, page: 116, sections: [3, 2])
        let captions = page.picture(at: 2).maxY + Metrics.Overview.captionBand
        let above = page.header(of: 1).minY - captions
        let below = page.picture(at: 3).minY - page.header(of: 1).maxY
        #expect(page.count == 5)
        #expect(abs(above - below) < 0.001)
        #expect(page.picture(at: 4).minY == page.picture(at: 3).minY)
        let end = page.picture(at: 3).maxY + Metrics.Overview.captionBand
        #expect(abs(page.height - (end + Metrics.Overview.bottomGap + 34)) < 0.001)
        #expect(page.nearestCard(at: CGPoint(x: 60, y: page.picture(at: 3).midY), offset: 0) == 3)
        let inGap = page.nearestCard(at: CGPoint(x: 201, y: page.picture(at: 3).midY), offset: 0)
        #expect(inGap == 3 || inGap == 4)
        #expect(
            page.nearestCard(at: CGPoint(x: 340, y: page.header(of: 1).minY + 2), offset: 0) == 4
        )
        let shown = page.offset(showing: 1, under: 62, in: 400)
        #expect(
            abs(shown - min(page.room(in: 400), page.header(of: 1).minY - 62 - Metrics.Home.top))
                < 0.001
        )
        #expect(page.offset(showing: 0, under: 62, in: 400) == 0)
        let folded = OverviewGrid(width: 402, top: 111, bottom: 34, page: 116, sections: [0, 2])
        #expect(folded.header(of: 1).minY == folded.header(of: 0).maxY + Metrics.Home.hostGap)
        #expect(folded.picture(at: 0).minY == folded.header(of: 1).maxY + Metrics.Home.worktreeGap)
    }

    @Test func aCardShowsItsPageFromUnderTheHeaderTheFirstLineWhereRexsIs() {
        let line = (116 + Metrics.Page.top - grid.crop) * grid.cardWidth / 402
        #expect(abs(line - Metrics.Overview.miniatureTop) < 0.0001)
    }

    @Test func atZeroTheTabsCardShowsItsWholePageFillingTheViewAndAtOneTheGridIsAsItIs() {
        let page = zoom.window(0).applying(zoom.transform(0)).offsetBy(
            dx: zoom.card.minX * zoom.scale(0),
            dy: zoom.card.minY * zoom.scale(0)
        )
        #expect(abs(page.minX - zoom.page.minX) < 0.001 && abs(page.minY - zoom.page.minY) < 0.001)
        #expect(abs(page.width - 402) < 0.001 && abs(page.height - 874) < 0.001)
        #expect(zoom.transform(1) == .identity)
        #expect(zoom.window(1) == CGRect(origin: .zero, size: zoom.card.size))
        #expect(abs(zoom.scale(0) - 402 / grid.cardWidth) < 0.0001 && zoom.scale(1) == 1)
        let line = CGPoint(x: zoom.card.minX, y: zoom.card.minY - zoom.crop / zoom.pageScale)
        let drawn = line.applying(zoom.transform(0))
        #expect(abs(drawn.x) < 0.001 && abs(drawn.y) < 0.001)
    }

    @Test func neighboursStayAroundTheTabsCardAtTheGridsScaleAsOneTransform() {
        let right = grid.picture(at: 1).applying(zoom.transform(0))
        #expect(abs(right.minX - (402 + Metrics.Overview.gap * zoom.scale(0))) < 0.0001)
        #expect(abs(right.width - 402) < 0.0001)
        for progress in [0.0, 0.3, 0.7, 1.0] {
            let transform = zoom.transform(progress)
            let tab = grid.picture(at: 0).applying(transform)
            let next = grid.picture(at: 1).applying(transform)
            let gap = (next.minX - tab.maxX) / zoom.scale(progress)
            #expect(abs(gap - Metrics.Overview.gap) < 0.0001)
        }
    }

    @Test func theTabsCardGrowsOutOfItsSlotOnlyUpAndDownAndIsRingedAtTheGrid() {
        let halfway = zoom.window(0.5)
        #expect(halfway.minX == 0 && halfway.width == zoom.card.width)
        #expect(halfway.minY < 0 && halfway.maxY > zoom.card.height)
        #expect(Zoom.caption(at: 0) == 0 && Zoom.caption(at: 0.25) == 0 && Zoom.caption(at: 1) == 1)
        #expect(
            Zoom.ring(at: 0) == 0 && Zoom.ring(at: 1) == 1 && Zoom.ring(at: 0.5) < 0.5
                && Zoom.ring(at: 1.05) == 1
        )
        #expect(Zoom.corners(at: 0) == 0 && Zoom.corners(at: 1) == Metrics.Overview.corners)
    }

    @Test func aPinchMovesTheZoomWithTheFingersAndSettlesPastItsThresholds() {
        #expect(zoom.progress(pinch: 1, from: 0) == 0)
        #expect(abs(zoom.progress(pinch: 1 / zoom.pageScale, from: 0) - 1) < 0.0001)
        #expect(zoom.progress(pinch: 1, from: 1) == 1)
        #expect(abs(zoom.progress(pinch: zoom.pageScale, from: 1)) < 0.0001)
        #expect(
            zoom.progressVelocity(pinch: -1, from: 0) > 0
                && zoom.progressVelocity(pinch: 1, from: 1) < 0
        )
    }

    @Test func aPinchSettlesOneLevelOutOrInPastItsThresholdsElseWhereItBegan() {
        #expect(SpaceLevel.session.settles(pinch: 0.8) == .repo)
        #expect(SpaceLevel.session.settles(pinch: 0.9) == .session)
        #expect(SpaceLevel.repo.settles(pinch: 0.8) == .deck)
        #expect(SpaceLevel.repo.settles(pinch: 1.2) == .session)
        #expect(SpaceLevel.repo.settles(pinch: 1.1) == .repo)
        #expect(SpaceLevel.deck.settles(pinch: 1.2) == .repo)
        #expect(SpaceLevel.deck.settles(pinch: 0.5) == .deck)
        #expect(SpaceLevel(progress: 0, deck: 0) == .session)
        #expect(SpaceLevel(progress: 1, deck: 0) == .repo)
        #expect(SpaceLevel(progress: 1, deck: 0.6) == .deck)
    }

    @Test func theDeckStandsItsCardsAsIOSsAppSwitcherDoes() {
        let deck = DeckLayout(page: CGSize(width: 402, height: 874))
        let measured = [
            (-2.0, CGRect(x: -3.4, y: 136.8, width: 268.2, height: 583.1)),
            (-1.0, CGRect(x: 19.5, y: 132.2, width: 272.4, height: 592.2)),
            (0.0, CGRect(x: 91.7, y: 127.7, width: 276.5, height: 601.2)),
            (1.0, CGRect(x: 307.3, y: 123.2, width: 280.7, height: 610.2)),
        ]
        for (places, frame) in measured {
            let slot = deck.slot(places)
            #expect(abs(slot.minX - frame.minX) < 1.5, "x of \(places)")
            #expect(abs(slot.minY - frame.minY) < 1.5, "y of \(places)")
            #expect(abs(slot.width - frame.width) < 1.5, "width of \(places)")
            #expect(abs(slot.height - frame.height) < 1.5, "height of \(places)")
        }
        #expect(deck.card(at: CGPoint(x: 320, y: deck.middle.midY)) == 1)
        #expect(deck.card(at: CGPoint(x: 200, y: deck.middle.midY)) == 0)
        #expect(deck.card(at: CGPoint(x: 50, y: deck.middle.midY)) == -1)
        #expect(deck.card(at: CGPoint(x: 200, y: 40)) == nil)
        #expect(abs(deck.places(at: 2 * deck.step)) < 0.0001)
        #expect(abs(deck.places(at: 3 * deck.step) - 1) < 0.0001)
        #expect(
            deck.frame(toward: deck.slot(1), at: 0) == CGRect(x: 0, y: 0, width: 402, height: 874)
        )
        #expect(deck.frame(toward: deck.slot(1), at: 1) == deck.slot(1))
        #expect(deck.progress(pinch: 1, from: 0) == 0)
        #expect(abs(deck.progress(pinch: Metrics.Deck.scale, from: 0) - 1) < 0.0001)
        #expect(abs(deck.progress(pinch: 1 / Metrics.Deck.scale, from: 1)) < 0.0001)
        #expect(deck.progress(pinch: 0.1, from: 0) == 1 && deck.progress(pinch: 3, from: 1) == 0)
        #expect(
            deck.progressVelocity(pinch: -1, from: 0) > 0
                && deck.progressVelocity(pinch: 1, from: 1) < 0
        )
    }

    @Test func repoDeckSwipePansClampsAndSettlesAtMostOneCardAlong() {
        let step: CGFloat = 100
        #expect(
            abs(RepoDeck.swipeOffset(from: 0, translation: -50, step: step, count: 3) - 0.5)
                < 0.0001
        )
        #expect(RepoDeck.swipeOffset(from: 0, translation: -500, step: step, count: 1) == 0.4)
        #expect(RepoDeck.swipeOffset(from: 0, translation: 500, step: step, count: 3) == -0.4)
        #expect(
            RepoDeck.settleTarget(from: 0, current: 0.2, velocity: -500, step: step, count: 3) == 1
        )
        #expect(
            RepoDeck.settleTarget(from: 0, current: 0.9, velocity: -5000, step: step, count: 3) == 1
        )
        #expect(
            RepoDeck.settleTarget(from: 0, current: 0.4, velocity: -500, step: step, count: 1) == 0
        )
        #expect(RepoDeck.shows(index: 0, anchor: 2, zooming: false))
        #expect(!RepoDeck.shows(index: 0, anchor: 3, zooming: false))
        #expect(RepoDeck.shows(index: 0, anchor: 5, zooming: true))
    }

    @Test func pastEitherEndThePinchGivesLessAndLessAndNeverFar() {
        let beyond = Zoom.stretch / (zoom.pageScale - 1)
        let closed = [0.3, 0.2, 0.1, 0.01].map { zoom.progress(pinch: $0, from: 0) }
        #expect(closed.allSatisfy { $0 > 1 && $0 < 1 + beyond })
        #expect(zip(closed, closed.dropFirst()).allSatisfy { $0 < $1 })
        let near = zoom.progress(pinch: 0.99 / zoom.pageScale, from: 0) - 1
        #expect(abs(near - 0.01 / (zoom.pageScale - 1)) < 0.001)
        let opened = [1.2, 2, 4, 40].map { zoom.progress(pinch: zoom.pageScale * $0, from: 1) }
        #expect(opened.allSatisfy { $0 < 0 && $0 > -beyond * zoom.pageScale })
        #expect(zip(opened, opened.dropFirst()).allSatisfy { $0 > $1 })
    }

    @MainActor
    @Test func deckTransformMatchesDeckLayoutAtEveryProgress() {
        let deck = DeckLayout(page: CGSize(width: 402, height: 874))
        var effect = DeckTransform(layout: deck, index: 0, zooming: true, deck: 0, deckAt: 0)
        #expect(effect.effectValue(size: deck.page).isIdentity)
        effect.animatableData = AnimatablePair(0.5, 0)
        let mid = deck.frame(toward: deck.slot(0), at: 0.5)
        let midTransform = effect.effectValue(size: deck.page)
        #expect(abs(midTransform.m31 - mid.minX) < 0.01 && abs(midTransform.m32 - mid.minY) < 0.01)
        #expect(abs(midTransform.m11 - mid.width / deck.page.width) < 0.0001)
        effect.animatableData = AnimatablePair(1, 0)
        let end = deck.slot(0)
        let endTransform = effect.effectValue(size: deck.page)
        #expect(abs(endTransform.m31 - end.minX) < 0.01 && abs(endTransform.m32 - end.minY) < 0.01)
        #expect(abs(endTransform.m11 - end.width / deck.page.width) < 0.0001)
    }

    @MainActor
    @Test func deckChatPreviewTrimsLongAnswersAtCleanBoundaries() {
        let short = "First paragraph.\n\nSecond paragraph."
        #expect(DeckChatPreview.trim(short, limit: 100) == short)
        let body = (1...20).map { "Paragraph \($0) with enough words to fill a line." }
            .joined(separator: "\n\n")
        let trimmed = DeckChatPreview.trim(body, limit: 200)
        #expect(trimmed.count <= 200)
        #expect(trimmed.hasSuffix("Paragraph 20 with enough words to fill a line."))
        #expect(trimmed.hasPrefix("Paragraph "))
    }

    @MainActor
    private func scratchPhone() -> Phone {
        Phone(
            folder: URL.temporaryDirectory.appending(path: UUID().uuidString),
            name: "iPhone",
            release: "0.1.0",
            commit: String(repeating: "0", count: 40),
            clock: ContinuousClock()
        )
    }

    @MainActor
    @Test func searchBlurKeepsNonEmptyQueryAndClosesEmptySearchWhileDismissClearsBoth() {
        let phone = scratchPhone()
        let navigator = Navigator(phone: phone)
        navigator.searching = true
        navigator.blurSearch()
        #expect(!navigator.searching)

        navigator.searching = true
        navigator.query = "koyo"
        navigator.blurSearch()
        #expect(navigator.searching && navigator.query == "koyo")

        navigator.settings = true
        #expect(!navigator.searching && navigator.query.isEmpty)
        navigator.settings = false

        navigator.searching = true
        navigator.query = "koyo"
        navigator.dismissSearch()
        #expect(!navigator.searching && navigator.query.isEmpty)
    }

    @MainActor
    private func overviewSpace() -> Space {
        let host = Device(
            key: DeviceKey(hex: "02"),
            name: "mac",
            address: "100.1.1.2:6278",
            build: Build(release: "1.0.0", commit: "c"),
            system: .macOS,
            state: .connected,
            services: [:]
        )
        let phone = scratchPhone()
        phone.take(.update(.state(.member(devices: [host], joins: 0))))
        phone.take(
            .update(
                .projects([
                    Project(
                        key: .minted("k"),
                        name: "koyo",
                        worktrees: [
                            Worktree(
                                id: "w1",
                                host: host.key,
                                path: "/w/koyo",
                                head: .branch("main"),
                                main: true,
                                container: nil,
                                said: nil
                            )
                        ]
                    )
                ])
            )
        )
        phone.take(
            .update(
                .threads(
                    host: host.key,
                    threads: [
                        ThreadSummary(
                            id: "c1",
                            cwd: "/w/koyo",
                            title: "Chat",
                            provider: .claude,
                            status: .idle,
                            unread: false,
                            tabOpen: true
                        )
                    ]
                )
            )
        )
        let space = Space(phone: phone, navigator: Navigator(phone: phone))
        space.viewport = CGSize(width: 402, height: 874)
        return space
    }

    @MainActor
    @Test func pinchingInFromOverviewTracksDeckLiveEvenAfterInitialOutwardWobble() {
        let center = CGPoint(x: 200, y: 400)
        let outwardFirst = overviewSpace()
        _ = outwardFirst.begin(at: center, opening: true)
        outwardFirst.change(to: 1.02)
        #expect(!outwardFirst.deckShown)
        outwardFirst.change(to: 0.85)
        #expect(outwardFirst.deckShown)
        #expect(outwardFirst.motion.deck > 0.4 && outwardFirst.motion.deck < 0.6)
        outwardFirst.change(to: 0.7)
        #expect(outwardFirst.motion.deck > 0.9)

        let inwardFirst = overviewSpace()
        _ = inwardFirst.begin(at: center, opening: false)
        inwardFirst.change(to: 0.98)
        #expect(inwardFirst.deckShown)
        inwardFirst.change(to: 1.3)
        #expect(!inwardFirst.deckShown)
        #expect(inwardFirst.focus != nil && inwardFirst.motion.progress < 1)
    }

    @MainActor
    @Test func inFlightZoomPausesCardAnimationsAndDefersSiblingSubscriptions() {
        let space = overviewSpace()
        #expect(space.context.animating && space.context.live)
        _ = space.begin(at: CGPoint(x: 200, y: 400), opening: true)
        #expect(!space.context.animating)
        space.upClose = true
        space.settled = .session
        space.motion.progress = 0
        #expect(space.context.animating && !space.context.live)
        _ = space.begin(at: CGPoint(x: 200, y: 400), opening: false)
        #expect(!space.context.animating && !space.context.live)
        space.settled = .repo
        #expect(space.context.animating && space.context.live)
    }
}
