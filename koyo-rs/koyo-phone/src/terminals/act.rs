//! What the mobile app asks of a terminal on a host (`terminals::act`).

use koyo_app_api::TerminalColors;
use koyo_term_api::Size;
use serde::{Deserialize, Serialize};

use super::SelectUnit;

/// What the app does to a terminal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    /// Attaches it in control, in the phone's `grid`, taking size and theme lead; its screens
    /// come as `Update::Frame`.
    Attach { grid: Size },
    /// Types `text`.
    Type { text: String },
    /// Presses the key `key` names, with the modifiers it names held: `esc`, `tab`, `up`,
    /// `ctrl+c`, `alt+b`.
    Key { key: String },
    /// Pastes `text`, which the daemon brackets as the program asked, at the bottom of its
    /// screen, as the Mac's paste is.
    Paste { text: String },
    /// Turns the wheel `rows` rows, negative being up, over the cell at `col` and `row` of the
    /// grid drawn, as the Mac's wheel turns over a terminal: a program that tracks the mouse is
    /// told of it at that cell, a full-screen one that doesn't is sent arrow keys, and otherwise
    /// the screen scrolls through the history, back to the bottom once something is typed.
    Wheel { rows: i32, col: u16, row: u16 },
    /// Clicks the cell at `col` and `row` of the grid drawn, as a tap on a program that tracks
    /// the mouse does: it's told of the left button pressed and let go there, as it asked to be,
    /// as the Mac's click tells it. A program that doesn't track the mouse is told nothing.
    Click { col: u16, row: u16 },
    /// Selects text from `(anchor_col, anchor_row)` to `(head_col, head_row)` on the grid drawn.
    Select {
        anchor_col: u16,
        anchor_row: u16,
        head_col: u16,
        head_row: u16,
        unit: SelectUnit,
    },
    /// Clears any active text selection on the terminal's screen.
    ClearSelection,
    /// Copies the currently selected text from the terminal's engine; answered with `Answer::Text`.
    Copy,
    /// Makes this phone's view lead the terminal's size and theme without writing to its program.
    Lead,
    /// Shows it in `grid` from now on, as the phone turns or its keyboard comes and goes.
    Resize { grid: Size },
    /// Draws its text and ground in `colors` from now on, where its program sets none: the pair
    /// of a Mac's look for the phone's appearance (`Update::Look`), tinted as the Mac draws it.
    Colors { colors: TerminalColors },
    /// Lets it go; it runs on. Watched, it's watched still, and leaves control without snapping
    /// the terminal's size back to another device.
    Detach,
    /// Watches it without taking control, as a split tab keeps each of its terminals: attached
    /// as an observer, which never sizes it nor types in it, its screens at the size another
    /// device leads coming as `Update::Frame`. Attached already, it stays as it is, and stays
    /// attached once let go.
    Watch,
    /// Watches it no more; let go unless it's attached in control.
    Unwatch,
    /// Ends its process and forgets it, whatever runs in it.
    Close,
}
