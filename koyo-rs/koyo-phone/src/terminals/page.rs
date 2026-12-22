//! The grid a terminal's page shows it in, and whose grid each screen is in: the phone's, in the
//! grid of now or in one the page showed it in before, which the terminal keeps until the daemon
//! has taken the next, or another device's.

use koyo_term_api::Size;

/// The grids a page asked to show its terminal in that it may still be in, oldest first, the grid
/// of now last; none while no page shows it.
#[derive(Debug, Default)]
pub(super) struct PageGrid {
    asked: Vec<Size>,
}

impl PageGrid {
    /// A page showing its terminal in `size`, or none.
    pub(super) fn new(size: Option<Size>) -> Self {
        Self {
            asked: size.into_iter().collect(),
        }
    }

    /// The grid now; `None` while no page shows it.
    pub(super) fn size(&self) -> Option<Size> {
        self.asked.last().copied()
    }

    /// A page shows the terminal in `size` from now on.
    pub(super) fn resize(&mut self, size: Size) {
        self.asked.push(size);
    }

    /// Whether a screen of `cols` by `rows` is in a grid another device leads: none the page
    /// asked for since the one the terminal was last seen in.
    pub(super) fn leads_elsewhere(&mut self, cols: u16, rows: usize) -> bool {
        let shown = |asked: &Size| asked.cols == cols && usize::from(asked.rows) == rows;
        let Some(at) = self.asked.iter().position(shown) else {
            return true;
        };
        self.asked.drain(..at);
        false
    }
}
