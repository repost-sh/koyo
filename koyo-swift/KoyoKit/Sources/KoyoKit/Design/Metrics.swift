import SwiftUI

/// The sizes the screens are drawn to, measured from Rex's screens in points
/// (`.artifacts/ledger/phone-ui/METRICS.md`), each where it was measured.
enum Metrics {
    /// The header a tab's page and the overview share.
    enum Header {
        /// The badge's face: wider than tall.
        static let badge = CGSize(width: 33, height: 25)
        static let title = Font.system(size: 15, weight: .semibold)
        static let subtitle = Font.system(size: 13)
        /// The room between the badge and the title.
        static let badgeGap: CGFloat = 10
        /// The room iOS's navigation bar takes under the status bar on an iPhone held upright,
        /// measured on iOS 26: what a session's page keeps clear for its header, whether the header
        /// shows yet or not, as the overview and the deck show none.
        static let height: CGFloat = 54
    }

    /// A terminal's page under the header.
    enum Page {
        /// From the header's bottom to the grid's first line, its capitals' tops 21 under the
        /// header's buttons, as Rex's, and from the screen's side to its first cell.
        static let top: CGFloat = 7
        static let side: CGFloat = 11
        /// From the screen's leading edge to the header's badge, and the room the header leaves for
        /// the buttons on each side of it.
        static let headerLeading: CGFloat = 76
        static let headerTrailing: CGFloat = 76
        /// From the safe area's bottom to the `+` while the keyboard is away.
        static let plusBottom: CGFloat = 6
        /// From the system's place for a leading item to the header's badge.
        static let headerNudge: CGFloat = 4

        /// The width available for a session's header inside a screen `width` points wide.
        static func headerWidth(for width: CGFloat) -> CGFloat {
            max(0, width - headerLeading - headerTrailing)
        }
    }

    /// The overview's grid, its cards and the chrome at its bottom.
    enum Overview {
        static let side: CGFloat = 24
        static let gap: CGFloat = 16.7
        /// A card's width over its height.
        static let aspect: CGFloat = 0.751
        static let corners: CGFloat = 22
        /// From a card's bottom to the next row's top: its caption and the room after it; and to
        /// its caption's bottom.
        static let caption: CGFloat = 68.3
        static let captionBand: CGFloat = 36
        static let ring: CGFloat = 3
        static let ringGap: CGFloat = 4
        /// A caption's badge of one pane: a tab of several stacks a card beside it.
        static let captionBadge = CGSize(width: 27.7, height: 21.7)
        /// Where the caption's badge sits from the card's leading edge and bottom.
        static let captionInset = CGSize(width: 6.7, height: 13.3)
        static let captionGap: CGFloat = 12
        static let captionFont: CGFloat = 15
        /// The page's first line under a card's top, at the grid's own size, its letters' tops 15
        /// under it, as Rex's: the page shows in its card from a little above the header's bottom.
        static let miniatureTop: CGFloat = 13
        /// Between a page's last row and the overview's bottom, the host, the repository's name and
        /// the dots, and the home's bar under them in the home's own overview.
        static let bottomGap: CGFloat = 8
        static let worktree = Font.system(size: 17, weight: .semibold)
        /// Under the dots, to the safe area's bottom.
        static let chromeBottom: CGFloat = 12
        /// The host popover: its width, its rows' font, glyph and check, and where they sit: with
        /// the symbols' and letters' own margins, a row's glyph 21.2 in, its name 59.5 in and the
        /// check 22 from the far side, as Rex's.
        static let popoverWidth: CGFloat = 277
        static let popoverFont = Font.system(size: 17)
        static let popoverGlyph = Font.system(size: 17)
        /// The check beside what's picked, Rex's 15 × 14.1 box.
        static let popoverCheck = Font.system(size: 17, weight: .semibold)
        static let popoverGlyphWidth: CGFloat = 30
        static let popoverLeading: CGFloat = 19.2
        static let popoverTrailing: CGFloat = 20.3
        static let popoverGap: CGFloat = 8.9
        /// A popover's row, as Rex's rows stand 43.7 apart.
        static let popoverRow: CGFloat = 43.7
        /// Above and below a popover's divider: 26 from it to the middle of the rows either side.
        static let popoverDivider: CGFloat = 4.15
        /// Add Host's globe, and the plus at its foot, out past the globe's corner.
        static let addHost = Font.system(size: 16)
        static let addHostPlus = Font.system(size: 8.8)
        static let addHostPlusOut: CGFloat = 2
        static let dot: CGFloat = 8
        static let dotTop: CGFloat = 14.4
    }

    /// The deck of every repository, as iOS's app switcher lays out its apps, measured from it
    /// on an iPhone 17 Simulator (402 × 874): each card the page shrunk, the one in the middle
    /// 0.6878 of it, each a place to the right 1.0152 times larger and lying over the one before;
    /// a card `r` places from the middle stands with its leading edge at `lead + reach × spread^r`
    /// of the page's width, so the card before the middle shows a strip of it and the next lies
    /// over its trailing side; every card's middle `middle` of the page's height down; each with
    /// the screen's own corners, shrunk, and its name over it.
    enum Deck {
        static let scale: CGFloat = 0.6878
        static let growth: CGFloat = 1.0152
        static let lead: CGFloat = -0.04
        static let reach: CGFloat = 0.268
        static let spread: CGFloat = 3
        static let middle: CGFloat = 0.49
        /// The screen's corners, which a card has at the page's size.
        static let corners: CGFloat = 55
        /// The line over a card that its name stands on, at the page's size, and its name's font
        /// and inset there; the name shows over the card in the middle and fades a place away.
        static let label: CGFloat = 60
        static let labelFont = Font.system(size: 22, weight: .semibold)
        static let labelInset: CGFloat = 34
        /// How far a card's shadow reaches, and how much darker each place to the left goes.
        static let shadow: CGFloat = 24
        static let dim: CGFloat = 0.08
    }

    /// The key bar's capsules and what they show.
    enum Keys {
        static let height: CGFloat = 44
        static let barPadding: CGFloat = 6
        static let barHeight: CGFloat = height + 2 * barPadding
        /// A key of a side capsule, and of the middle one.
        static let side: CGFloat = 40.3
        static let middle: CGFloat = 40
        /// From a side capsule's end to its first key's room.
        static let sideInset: CGFloat = 4.2
        static let edge: CGFloat = 5
        static let gap: CGFloat = 8
        /// How far the middle capsule fades, keys and glass, at an edge with more keys beyond it.
        static let fade: CGFloat = 34
        /// The size symbols are drawn at, light, as Rex's thin ones are.
        static let symbol = Font.system(size: 20, weight: .light)
        static let glyph = Font.system(size: 20, weight: .light, design: .monospaced)
        /// The D-pad's own symbol, which Rex draws larger than the others.
        static let dpad = Font.system(size: 25.5, weight: .light)
        static let plus = CGSize(width: 33, height: 24)
        static let plusGlyph = Font.system(size: 14, weight: .semibold)
    }

    /// A chat's timeline: the person's messages, in bubbles on the trailing side, and the cards of
    /// what a run did.
    enum Chat {
        /// Around a message's words in its bubble.
        static let bubble = EdgeInsets(top: 9, leading: 14, bottom: 9, trailing: 14)
        /// How round a message's bubble is.
        static let bubbleCorners: CGFloat = 18
        /// The room a bubble leaves on the leading side, so it never runs the full width.
        static let bubbleInset: CGFloat = 56
        /// How round a card of work, of files or of subagents is, and a failure's.
        static let cardCorners: CGFloat = 14
        /// A step of work's line, smaller than the chat's words as the Mac's is, its mark, and
        /// the room the mark takes, which what the step gave back is indented by.
        static let work = Font.subheadline
        static let workMark = Font.system(size: 13)
        static let workMarkWidth: CGFloat = 16
        static let workIndent: CGFloat = 24
        /// The tallest what a tool printed gets before it scrolls.
        static let outputHeight: CGFloat = 240
        /// The room around a word under a waiting message being changed, Cancel or Save, which
        /// a finger reaches it by.
        static let wordReach: CGFloat = 8
        /// How many lines of a message show until it's opened.
        static let collapsedLines: CGFloat = 8
        /// The round button that takes a chat back to its end, and its room over the composer.
        static let toEnd: CGFloat = 38
        static let toEndGap: CGFloat = 10
        /// How far from a chat's end its timeline may stop and still count as at it: as far as
        /// that button and its room reach over the timeline.
        static let toEndReach: CGFloat = toEnd + toEndGap
        /// An answer revealed as it streams in (`AnswerReveal`, `RevealPace`): the fewest of its
        /// letters a second it shows while it has some to show, about a word every two refreshes
        /// at 120 Hz; the furthest behind what came it falls, in seconds; and how long a word it
        /// reveals takes to fade in.
        static let revealPace: Double = 400
        static let revealLag: Double = 0.25
        static let fadeIn: Double = 0.15
        /// How tall the chat composer's bar stands before a live chat measures it.
        static let composerFallback: CGFloat = 102
        /// Padding around the chat timeline's rows, shared with miniature deck previews.
        static let timelineHorizontal: CGFloat = 18
        static let timelineVertical: CGFloat = 12
    }

    /// What goes on in a session, the Mac's signs a third larger (`chat/sign.rs`).
    enum Sign {
        static let dot: CGFloat = 9
        static let spinner: CGFloat = 13
        static let line: CGFloat = 2.6
        static let gap: CGFloat = 5
        static let count = Font.system(size: 10)
        /// How far up from the spinner's top the count is.
        static let raised: CGFloat = 5
        /// From a name to its sign.
        static let lead: CGFloat = 7
    }

    /// A tab's info: its mark on the strip and on the map, and its sections' rows.
    enum Info {
        static let stripGlyph = Font.system(size: 13, weight: .semibold)
        static let mapGlyph = Font.system(size: 10, weight: .semibold)
        /// The column the marks at the head of a row stand in, and the room after it.
        static let mark: CGFloat = 24
        static let markGap: CGFloat = 10
        static let rowMark = Font.system(size: 15)
        /// Over and under a line that stands under another, closer than the list's own rows.
        static let underInset: CGFloat = 6
        /// A phase's mark and a sub-step's.
        static let phaseMark = Font.system(size: 17)
        static let stepMark = Font.system(size: 14)
        /// How far the plan has come, the one number the page is read for.
        static let percent = Font.system(.largeTitle, design: .rounded, weight: .semibold)
        /// From the header to the first section, and from the last one to the strip.
        static let top: CGFloat = 8
    }

    /// The home's hosts, worktrees and rows.
    enum Home {
        static let hostName = Font.system(size: 18, weight: .semibold)
        static let hostMore = Font.system(size: 18, weight: .medium)
        static let worktree = Font.system(size: 16, weight: .semibold)
        /// The machine a worktree lives on, in the column of the glyphs before its name.
        static let hostBadge = Font.system(size: 14)
        static let side: CGFloat = 16
        /// A repository's name's line, as tall as its menu's room, and a worktree's, as tall as its
        /// buttons'.
        static let titleRow: CGFloat = 44
        static let worktreeRow: CGFloat = 40
        /// From a card's edge to a row's badge, which the host's glyph and the worktree's name
        /// line up with too.
        static let inset: CGFloat = 17.5
        /// From a host's name to its first worktree's, from that to its card, and from a host's
        /// last card to the next host.
        static let hostGap: CGFloat = 2
        static let worktreeGap: CGFloat = 5.8
        static let hostSpacing: CGFloat = 32.8
        /// From the safe area's top to the first host, and from a host to its "No sessions".
        static let top: CGFloat = 3
        static let emptyTop: CGFloat = 3
        static let corners: CGFloat = 26
        static let row: CGFloat = 52
        static let badge = CGSize(width: 34, height: 26.6)
        static let badgeGap: CGFloat = 9
        /// From the host's glyph to its name.
        static let hostNameGap: CGFloat = 8.5
        static let title = Font.system(size: 17)
        static let chevron = Font.system(size: 13, weight: .semibold)
        static let plus = Font.system(size: 15.2)
        static let fold = Font.system(size: 12.5)
        /// The worktree's `(+)` and chevron: their rooms, and from the chevron to the card's edge.
        static let worktreeButton: CGFloat = 30
        static let worktreeTrailing: CGFloat = 9
        /// The bar at the bottom: its round buttons, the search and filter capsule, its margins.
        static let barButton: CGFloat = 49
        static let barPill = CGSize(width: 97, height: 49)
        static let barSide: CGFloat = 27.4
        static let barGap: CGFloat = 10.8
        /// How far into the home indicator's room the bar sits while the keyboard is away, and the
        /// room it leaves over the keyboard while search is open.
        static let barSink: CGFloat = 5.3
        static let searchKeyboardGap: CGFloat = 10
    }
}
