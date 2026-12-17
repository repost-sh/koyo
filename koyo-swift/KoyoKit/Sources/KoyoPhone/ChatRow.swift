import KoyoWire
import Observation

/// A row of an open chat as its screens draw it (`ChatSession.rows`): the core's row, and what it
/// shows (`RowShows`). It's the same row for as long as it shows, and what it shows changes in it
/// alone, so text streaming into an answer draws that row again and no other.
@MainActor
@Observable
package final class ChatRow: Identifiable {
    package let id: RowID
    /// The core's row: which it is, what it shows by places in the chat, its words and its work.
    package private(set) var row: Row
    /// What it shows, read from the chat.
    package private(set) var shows: RowShows

    init(_ row: Row, shows: RowShows) {
        id = row.id
        self.row = row
        self.shows = shows
    }

    /// Shows `row` as the core laid it out now, showing `shows`: drawn again only if either is
    /// another.
    func show(_ row: Row, _ shows: RowShows) {
        if self.row != row { self.row = row }
        if self.shows != shows { self.shows = shows }
    }

    /// Grows the text of `item`, an item it shows, by `text`.
    func grow(_ item: String, by text: String) {
        shows = shows.growing(item, by: text)
    }
}
