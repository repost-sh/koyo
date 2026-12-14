import KoyoPhone
import KoyoWire
import SwiftUI

/// A card of the overview at the zoom: its picture, the tab's being its live page; the tab's
/// outline, grey while it's large and brightening into the white ring as it shrinks, the others'
/// none; and its caption under it, at the grid's scale. Zoomed out, it opens its session at a
/// touch, and held, it offers to close it.
struct OverviewCard: View {
    let session: Session
    /// Whether it's the tab's card, which the ring is around.
    let ringed: Bool
    /// Where its picture sits in the grid.
    let picture: CGRect
    let grid: OverviewGrid
    /// The zoom about the tab's card, while the tab is on its page.
    let zoom: Zoom?
    /// Where the space is, 0 the tab's page and 1 the overview.
    let progress: CGFloat
    /// The tab, whose card draws its live page.
    let tab: SpaceTab?
    /// The system's appearance, which a chat's page is drawn in.
    let scheme: ColorScheme
    /// The header's bottom and the room the screen keeps at its bottom edge, and what the tab's
    /// page keeps clear at its bottom.
    let insets: EdgeInsets
    let pageBottom: CGFloat
    /// The space's size, which a card off the tab's page is drawn at.
    let viewport: CGSize
    let open: () -> Void
    let close: () -> Void
    /// Makes another session the tab, as the tab's page settles on a pane of it.
    let take: (Session) -> Void
    @Environment(Phone.self) private var phone

    var body: some View {
        let scale = zoom?.scale(progress) ?? 1
        let frame =
            zoom.map { ringed ? $0.focus(progress) : $0.place(picture, at: progress) } ?? picture
        let corners = Metrics.Overview.corners * scale * (ringed ? min(1, progress / 0.12) : 1)
        ZStack(alignment: .topLeading) {
            content(frame: frame)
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
                        Button(action: open) {
                            Color.clear.contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(session.title)
                        .accessibilityAddTraits(ringed ? .isSelected : [])
                        .accessibilityIdentifier("card-\(session.accessibilityID)")
                        .contextMenu {
                            Button(session.closing, systemImage: "xmark", role: .destructive) {
                                close()
                            }
                        }
                    }
                }
                .frame(width: frame.width, height: frame.height, alignment: .topLeading)
                .offset(x: frame.minX, y: frame.minY)
            caption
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

    /// What it shows at the zoom, in `frame`: the tab's live page, drawn at the page's size and
    /// scaled into the card, from its top on the page to the grid's crop in the overview, a
    /// terminal's `+` kept at the card's bottom and fading as it shrinks, a chat's in the
    /// system's appearance; or another session's picture at the grid's scale, from the grid's
    /// crop, a chat's following it while the overview shows.
    @ViewBuilder
    private func content(frame: CGRect) -> some View {
        if ringed, let tab, let zoom {
            let shrink = frame.width / zoom.page.width
            let crop = zoom.crop(progress)
            let page = EdgeInsets(top: insets.top, leading: 0, bottom: pageBottom, trailing: 0)
            Group {
                switch tab {
                case .terminal(let terminal):
                    TerminalPage(
                        tab: terminal,
                        title: session.title,
                        worktree: Directory(phone).place(of: session.id)?.place.worktree,
                        insets: page,
                        lift: max(0, zoom.page.height - crop - frame.height / shrink),
                        strip: Zoom.strip(at: progress),
                        show: take
                    )
                case .chat(let chat):
                    ChatPage(tab: chat, insets: page)
                        .environment(\.colorScheme, scheme)
                }
            }
            .frame(width: zoom.page.width, height: zoom.page.height)
            .offset(y: -crop)
            .scaleEffect(shrink, anchor: .topLeading)
            .frame(width: frame.width, height: frame.height, alignment: .topLeading)
            .allowsHitTesting(progress == 0)
        } else {
            let page = zoom?.page.size ?? viewport
            let crop = OverviewGrid(width: page.width, top: insets.top, bottom: insets.bottom).crop
            CardPreview(
                session: session,
                screen: screen,
                page: page,
                top: insets.top,
                seen: crop + page.width / Metrics.Overview.aspect,
                live: progress > 0,
                scheme: scheme
            )
            .offset(y: -crop)
            .scaleEffect(page.width > 0 ? frame.width / page.width : 1, anchor: .topLeading)
            .frame(width: frame.width, height: frame.height, alignment: .topLeading)
        }
    }

    /// The last screen the session showed on this phone, for a terminal attached here before.
    private var screen: TerminalFrame? {
        guard case .terminal(let host, let terminal) = session else { return nil }
        return phone.screens[TerminalKey(host: host, terminal: terminal.record.handle)]
    }

    /// Its caption: its badge, and its title, bright and bold when ringed, a little quieter and
    /// regular when not.
    private var caption: some View {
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
}
