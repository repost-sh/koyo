import KoyoPhone
import KoyoWire
import SwiftUI

/// A card of the overview, laid out at the grid's own size in its place, `picture`, the same view
/// whether it's the tab's or not: its session's page drawn at the page's size and shrunk to the
/// card's width from where the card shows it (`CardContext.crop`), a chat's the same page whether
/// it's the tab's or not, so it only scales as the zoom goes; shown through its outline
/// (`CardFrame`), the tab's ringed; its caption under it. The tab's card on its page, `zoom`
/// about it, draws the tab's live page and goes with the zoom, reading it frame by frame, another
/// session becoming the tab as a terminal's page settles on a pane of it (`take`). At rest on the
/// overview it opens its session at a touch, and held, it offers to close it; and there every card
/// reads the zoom (`readsZoom`), so the one a touch makes the tab follows the zoom that begins
/// with it. While the space rests on the tab's page, every other card is kept as it stands but
/// drawn and said aloud no more, its caption gone (`kept`), so zooming out shows it as it was.
struct OverviewCard: View {
    let session: Session
    let worktree: Worktree
    let picture: CGRect
    let grid: OverviewGrid
    let zoom: Zoom?
    let context: CardContext
    var stacked = false
    let open: () -> Void
    let close: () -> Void

    /// Whether it's the tab's card, which the ring is around.
    private var ringed: Bool { session.id == context.focus }

    /// Whether it reads the zoom: as the tab's card on its page, which goes with it; and at rest on
    /// the overview, where a touch makes it the tab as the zoom begins, in the same moment: a card
    /// that starts reading the zoom only then reads where it was and misses where it goes, as
    /// SwiftUI has what changed as the zoom begins drawn before the zoom moves.
    private var readsZoom: Bool { zoom != nil || context.touchable }

    /// Whether it's kept up close, another card than the tab's while the space rests on the tab's
    /// page.
    private var kept: Bool { context.upClose && !ringed }

    var body: some View {
        let page = context.viewport
        let shrink = page.width > 0 ? picture.width / page.width : 1
        let crop = context.crop(of: session, on: grid)
        ZStack(alignment: .topLeading) {
            CardFace(
                session: session,
                worktree: worktree,
                context: context,
                live: zoom != nil,
                shrink: shrink
            )
            .frame(width: page.width, height: page.height)
            .scaleEffect(shrink, anchor: .topLeading)
            .offset(y: -crop * shrink)
            .frame(width: picture.width, height: picture.height, alignment: .topLeading)
            .modifier(
                CardFrame(
                    motion: context.motion,
                    zoom: zoom,
                    card: picture.size,
                    ringed: ringed,
                    reads: readsZoom
                )
            )
            .overlay { touch }
            .opacity(kept ? 0 : 1)
            .accessibilityHidden(kept)
            if !kept {
                caption
                    .offset(y: picture.height)
                    .modifier(
                        CaptionShows(motion: context.motion, zoomed: zoom != nil, reads: readsZoom)
                    )
            }
        }
        .offset(x: picture.minX, y: picture.minY)
    }

    /// What takes a touch at rest on the overview: the card opens its session, and held, offers to
    /// close it.
    @ViewBuilder private var touch: some View {
        if context.touchable {
            Button(action: open) {
                Color.clear.contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(session.title)
            .accessibilityValue(Words.activity(session.activity) ?? "")
            .accessibilityAddTraits(ringed ? .isSelected : [])
            .accessibilityIdentifier("card-\(session.accessibilityID)")
            .contextMenu {
                Button(session.closing, systemImage: "xmark", role: .destructive) {
                    close()
                }
            }
        }
    }

    /// Its caption, under its picture: its badge, its title, bold when ringed, a little quieter and
    /// regular when not, and what goes on in it.
    private var caption: some View {
        HStack(spacing: Metrics.Overview.captionGap) {
            SessionBadge(
                kind: session.badge,
                size: Metrics.Overview.captionBadge,
                stack: stacked ? .above : nil
            )
            FittedTitle(
                title: session.title,
                place: session.place,
                titleStyle: ringed ? AnyShapeStyle(.primary) : AnyShapeStyle(Palette.caption)
            )
            .font(
                .system(size: Metrics.Overview.captionFont, weight: ringed ? .semibold : .regular)
            )
            ActivitySign(activity: session.activity)
            Spacer(minLength: 0)
        }
        .frame(
            width: max(0, grid.cardWidth - Metrics.Overview.captionInset.width),
            alignment: .leading
        )
        .padding(.leading, Metrics.Overview.captionInset.width)
        .padding(.top, Metrics.Overview.captionInset.height)
        .accessibilityHidden(true)
    }
}

/// What a card shows of its session at the page's size: a chat's page itself, the tab's chat's
/// live, its composer showing only up close, and another chat's following its chat while the
/// cards follow their sessions, kept as it stands while they don't; the tab's terminal's attached
/// page, `live`, its `+` showing only up close, drawn at the scale the space last rested at; the
/// tab's live page clear of the keyboard as it comes and goes (`SpaceMotion.bottom`); or another
/// terminal's screen as its page draws it (`CardPreview`), drawn for the card's scale, `shrink`,
/// and what holds the card. Only the tab's page up close is touched; what's drawn on the tab's
/// live page moves on its own, and on another card only while the cards follow their sessions.
private struct CardFace: View {
    let session: Session
    let worktree: Worktree
    let context: CardContext
    let live: Bool
    let shrink: CGFloat
    @Environment(Phone.self) private var phone
    @Environment(\.terminalZoom) private var held
    @Environment(\.liveAnimations) private var moving

    var body: some View {
        let insets = EdgeInsets(
            top: context.header,
            leading: 0,
            bottom: live && context.upClose ? context.motion.bottom : context.pageBottom,
            trailing: 0
        )
        Group {
            switch (session, context.tab) {
            case (.chat(let host, let thread), let tab):
                if !context.deck, live, let chatTab = tab?.chat {
                    SplitChatPage(
                        tab: chatTab,
                        worktree: worktree,
                        insets: insets,
                        composer: context.upClose ? 1 : 0,
                        follows: true
                    )
                    .environment(\.terminalZoom, context.drawn)
                } else {
                    let chat = phone.chat(ChatKey(host: host, thread: thread.id))
                    DeckChatPreview(
                        session: chat,
                        page: context.viewport,
                        bottom: insets.bottom,
                        composer: context.composer,
                        maxRows: context.deck
                            ? DeckChatPreview.maxRows : DeckChatPreview.overviewRows
                    )
                    .followChat(chat, when: context.live)
                }
            case (.terminal, .terminal(let terminal)?) where live:
                TerminalPage(
                    tab: terminal,
                    title: session.title,
                    worktree: worktree,
                    insets: insets,
                    strip: context.upClose ? 1 : 0
                )
                .environment(\.terminalZoom, context.drawn)
            case (.terminal(let host, let terminal), _):
                CardPreview(
                    key: TerminalKey(host: host, terminal: terminal.record.handle),
                    preview: terminal.preview,
                    page: context.viewport,
                    top: context.header,
                    live: context.live
                )
                .environment(\.terminalZoom, held * shrink)
            }
        }
        .environment(\.liveAnimations, moving && context.animating && (live || context.live))
        .allowsHitTesting(live && context.upClose)
    }
}

/// A card's outline at the zoom, the frame by frame part of it read from `motion` while it's the
/// tab's card on its page, `zoom` about it (`RingedFrame`); else its card as it stands. It
/// `reads` `motion` only while its card reads the zoom, so a frame of a pinch redraws no other
/// card's outline.
private struct CardFrame: ViewModifier {
    let motion: SpaceMotion
    let zoom: Zoom?
    let card: CGSize
    let ringed: Bool
    let reads: Bool

    func body(content: Content) -> some View {
        let progress = reads ? motion.progress : 1
        content.modifier(
            RingedFrame(
                zoom: zoom,
                progress: zoom == nil ? 1 : progress,
                card: card,
                ringed: ringed
            )
        )
    }
}

/// The tab's card's caption while it's on its page at the zoom, read from `motion`
/// (`CaptionFade`); every other card's always. It `reads` `motion` only while its card reads the
/// zoom.
private struct CaptionShows: ViewModifier {
    let motion: SpaceMotion
    let zoomed: Bool
    let reads: Bool

    func body(content: Content) -> some View {
        let progress = reads ? motion.progress : 1
        content.modifier(CaptionFade(progress: zoomed ? progress : 1))
    }
}
