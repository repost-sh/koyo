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
    }

    /// A terminal's page under the header.
    enum Page {
        /// From the header's bottom to the grid's first line, and from the screen's side to its
        /// first cell.
        static let top: CGFloat = 11
        static let side: CGFloat = 11
        /// From the screen's leading edge to the header's badge, and the room the header leaves for
        /// the buttons on each side of it.
        static let headerLeading: CGFloat = 76
        static let headerTrailing: CGFloat = 76
        /// From the safe area's bottom to the `+` while the keyboard is away.
        static let plusBottom: CGFloat = 6
        /// From the system's place for a leading item to the header's badge.
        static let headerNudge: CGFloat = 4
    }

    /// The overview's grid, its cards and the chrome at its bottom.
    enum Overview {
        static let side: CGFloat = 24
        static let gap: CGFloat = 16.7
        /// From the header's bottom to the first row of cards.
        static let top: CGFloat = 24
        /// A card's width over its height.
        static let aspect: CGFloat = 0.751
        static let corners: CGFloat = 22
        /// From a card's bottom to the next row's top: its caption and the room after it.
        static let caption: CGFloat = 68.3
        static let ring: CGFloat = 3
        static let ringGap: CGFloat = 4
        static let captionBadge = CGSize(width: 34, height: 23)
        /// Where the caption's badge sits from the card's leading edge and bottom.
        static let captionInset = CGSize(width: 6.7, height: 13.3)
        static let captionGap: CGFloat = 11.7
        static let captionFont: CGFloat = 15
        /// What the overview's bottom floats over: the host, the worktree's name, the dots.
        static let bottom: CGFloat = 170
        static let pillHeight: CGFloat = 40
        static let pillInset: CGFloat = 16
        static let pillFont = Font.system(size: 15, weight: .medium)
        static let pillGlyph = Font.system(size: 15)
        static let pillGlyphWidth: CGFloat = 26.7
        static let pillGlyphGap: CGFloat = 11
        static let pillChevron = Font.system(size: 11, weight: .semibold)
        static let pillChevronGap: CGFloat = 9.6
        static let worktree = Font.system(size: 17, weight: .semibold)
        static let worktreeTop: CGFloat = 14
        /// Under the dots, to the safe area's bottom.
        static let chromeBottom: CGFloat = 12
        /// The host popover: its width, its rows' font, glyph and check, its inset and the room
        /// from a glyph to its name.
        static let popoverWidth: CGFloat = 279
        static let popoverFont = Font.system(size: 17)
        static let popoverGlyph = Font.system(size: 17)
        /// The check beside what's picked, Rex's 15 × 14.1 box.
        static let popoverCheck = Font.system(size: 13.8, weight: .semibold)
        static let popoverGlyphWidth: CGFloat = 30
        static let popoverInset: CGFloat = 24
        static let popoverGap: CGFloat = 8
        /// A popover's row, as Rex's rows stand 43.7 apart.
        static let popoverRow: CGFloat = 43.7
        static let dot: CGFloat = 8
        static let dotTop: CGFloat = 14.4
    }

    /// The key bar's capsules and what they show.
    enum Keys {
        static let height: CGFloat = 44
        /// A key of a side capsule, and of the middle one.
        static let side: CGFloat = 42
        static let middle: CGFloat = 40
        static let edge: CGFloat = 5
        static let gap: CGFloat = 8
        /// The size symbols are drawn at, light, as Rex's thin ones are.
        static let symbol = Font.system(size: 20, weight: .light)
        static let glyph = Font.system(size: 20, weight: .light, design: .monospaced)
        /// The D-pad's own symbol, which Rex draws larger than the others.
        static let dpad = Font.system(size: 25.5, weight: .light)
        static let plus = CGSize(width: 33, height: 24)
        static let plusGlyph = Font.system(size: 14, weight: .semibold)
    }

    /// The home's hosts, worktrees and rows.
    enum Home {
        static let hostName = Font.system(size: 18, weight: .semibold)
        static let hostGlyph = Font.system(size: 19)
        static let hostMore = Font.system(size: 18, weight: .medium)
        static let worktree = Font.system(size: 16, weight: .semibold)
        static let side: CGFloat = 16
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
        /// How far into the home indicator's room the bar sits.
        static let barSink: CGFloat = 5.3
    }
}
