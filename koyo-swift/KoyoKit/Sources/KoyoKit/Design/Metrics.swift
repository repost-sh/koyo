import SwiftUI

/// The sizes the screens are drawn to, measured from Rex's screens in points
/// (`.artifacts/ledger/phone-ui/METRICS.md`), each where it was measured.
enum Metrics {
    /// The header of a session's screen: a pill of glass as tall as the buttons on each side of it,
    /// measured from WhatsApp's.
    enum Header {
        static let pill: CGFloat = 44
        /// The badge's face, round, and the room around it at the pill's end.
        static let badge = CGSize(width: 36, height: 36)
        static let badgeInset: CGFloat = 4
        static let title = Font.system(size: 17, weight: .semibold)
        static let subtitle = Font.system(size: 13)
        /// The room between the badge and the title, and from the title to the pill's end.
        static let badgeGap: CGFloat = 7
        static let trailing: CGFloat = 17
        /// The room iOS's navigation bar takes under the status bar on an iPhone held upright,
        /// measured on iOS 26: what a session's page keeps clear for its header.
        static let height: CGFloat = 54
    }

    /// A terminal's page under the header.
    enum Page {
        /// Around the grid: from the header's bottom to its first line, and from the screen's
        /// side to its first cell.
        static let margin: CGFloat = 4
        /// Around what a pane the phone doesn't draw says of itself.
        static let card: CGFloat = 22
        /// The room the header leaves on each side of it, for the button there and around it.
        static let headerSide: CGFloat = 80
        /// From the safe area's bottom to the `+` while the keyboard is away.
        static let plusBottom: CGFloat = 6
        /// From the system's place for a leading item to the header's pill, which stands closer to
        /// the back button.
        static let headerNudge: CGFloat = -4

        /// The most there is for a session's header inside a screen `width` points wide.
        static func headerWidth(for width: CGFloat) -> CGFloat {
            max(0, width - 2 * headerSide)
        }
    }

    /// The popovers of a session's screen, the worktrees of its header and what its `+` makes:
    /// their width, their rows' font, glyph and check, and where they sit: with the symbols' and
    /// letters' own margins, a row's glyph 21.2 in, its name 59.5 in and the check 22 from the far
    /// side, as Rex's host popover.
    enum Popover {
        static let width: CGFloat = 277
        static let font = Font.system(size: 17)
        static let glyph = Font.system(size: 17)
        /// The check beside what's picked, Rex's 15 × 14.1 box.
        static let check = Font.system(size: 17, weight: .semibold)
        static let glyphWidth: CGFloat = 30
        static let leading: CGFloat = 19.2
        static let trailing: CGFloat = 20.3
        static let gap: CGFloat = 8.9
        /// A row, as Rex's rows stand 43.7 apart.
        static let row: CGFloat = 43.7
    }

    /// Add Host's globe, and the plus at its foot, out past the globe's corner.
    enum AddHost {
        static let globe = Font.system(size: 16)
        static let plus = Font.system(size: 8.8)
        static let plusOut: CGFloat = 2
    }

    /// The font size a pinch comes to, over the terminal it's of.
    enum FontSize {
        static let value = Font.system(size: 28, weight: .semibold, design: .rounded)
        /// The room of a size of two digits, which one of a single digit keeps.
        static let width: CGFloat = 78
        static let padding = EdgeInsets(top: 14, leading: 24, bottom: 14, trailing: 24)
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
        /// The room an answer's bubble leaves on the trailing side: less, for its tables and code.
        static let answerInset: CGFloat = 24
        /// How far out of its bubble a tail reaches, how far up the bubble's side it starts, and how
        /// far in from that side it meets the bubble's foot.
        static let tail: CGFloat = 6
        static let tailUp: CGFloat = 9
        static let tailIn: CGFloat = 8
        /// When a message was said, how far from the end of its words, and how far under them.
        static let time = Font.caption2
        static let timeGap: CGFloat = 10
        static let timeUnder: CGFloat = 3
        /// Over and under the words that mark where what's unread starts, in their band.
        static let unread: CGFloat = 6
        /// How big a picture a message attached shows, the one picture an answer shows, and one a
        /// tool gave back.
        static let attachedPicture: CGFloat = 112
        static let answerPicture: CGFloat = 160
        static let workPicture: CGFloat = 56
        /// How high a picture a step of work gave back gets once the step is opened.
        static let openedPicture: CGFloat = 240
        /// How round a picture's corners are.
        static let pictureCorners: CGFloat = 8
        /// How far a picture open is pulled down for letting it go to close it.
        static let pictureLetGo: CGFloat = 110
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
        static let composerFallback: CGFloat = Metrics.Composer.control + Metrics.Composer.bottom
        /// Padding around the chat timeline's rows.
        static let timelineHorizontal: CGFloat = 18
        static let timelineVertical: CGFloat = 12
    }

    /// A space's mark, the Mac's at its sidebar's foot a third larger (`shell/sidebar/foot.rs`):
    /// a dot as high as the capsule of the space shown is, the room round a mark that takes a
    /// touch, how far apart two dots stand with that room and at the closest, and from the
    /// capsule's ends to the marks; the strength of a space not shown; how long
    /// the capsule takes to stretch and the strength to change; the dot of a space waiting for the
    /// person and the spinner of one at work, and how far from the mark's middle they stand,
    /// across and up.
    enum SpaceMark {
        static let dot: CGFloat = 9.3
        static let capsule: CGFloat = 26.7
        static let room: CGFloat = 29.3
        static let loose: CGFloat = room - dot
        static let tight: CGFloat = 5.3
        static let side: CGFloat = 6
        static let resting: Double = 0.4
        static let stretch: TimeInterval = 0.3
        static let fade: TimeInterval = 0.22
        static let pill: CGFloat = 6.7
        static let ring: CGFloat = 10
        static let signAt: CGFloat = 6.7
    }

    /// The accounts' button on the home's bar, one ring or a gauge for each provider, and the panel
    /// it opens, the Mac's (`accounts/panel.rs`).
    enum Accounts {
        static let ring: CGFloat = 22
        static let ringLine: CGFloat = 3
        static let gauge: CGFloat = 17
        static let gaugeMark: CGFloat = 14
        static let markGap: CGFloat = 4
        static let gaugeGap: CGFloat = 8
        static let width: CGFloat = 320
        static let inset: CGFloat = 14
        /// The room of the dot before the account in use, which everything under a name stands
        /// clear of.
        static let indent: CGFloat = 16
        static let dot: CGFloat = 8
        static let heading: CGFloat = 16
        static let rowInset: CGFloat = 8
        static let lineGap: CGFloat = 5
        static let columnGap: CGFloat = 9
        static let nameWidth: CGFloat = 66
        static let percentWidth: CGFloat = 38
        static let leftWidth: CGFloat = 54
        static let bar: CGFloat = 6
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
        /// From a repository's name to the chevron after it, and from that to what goes on.
        static let foldGap: CGFloat = 7
        /// A space's name, heading its page of the list, and from it to the first repository.
        static let spaceName = Font.system(size: 30, weight: .bold)
        static let spaceGap: CGFloat = 4
        /// The worktree's `(+)` and chevron: their rooms, and from the chevron to the card's edge.
        static let worktreeButton: CGFloat = 30
        static let worktreeTrailing: CGFloat = 9
        /// The bar at the bottom: its round buttons, the accounts' capsule while it shows two, its
        /// margins. The filter's glyph, on the line of a space's name.
        static let barButton: CGFloat = 49
        static let barPill = CGSize(width: 97, height: 49)
        static let filter = Font.system(size: 19)
        static let barSide: CGFloat = 27.4
        static let barGap: CGFloat = 10.8
        /// How far into the home indicator's room the bar sits.
        static let barSink: CGFloat = 5.3
        /// The room between the bar's line and what stands over it.
        static let overLine: CGFloat = 10
    }
}
