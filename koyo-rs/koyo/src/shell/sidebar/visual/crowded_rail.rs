//! The top rail crowded (`docs/sidebar.md` 1): pages pinned, and more loose pages and checkout's
//! tabs than the rail has room for, each tab as wide as its title has it, none over another; then
//! the strip scrolled along to its end by a wheel, its last tab in sight and the pinned pages' pill
//! where it was.

use gpui_kit::{Bounds, Pixels, point, px};

use super::acts::{Part, save_with, settle};
use super::pins::bounds;
use super::rail::start;
use crate::visual::{Drawn, Result};

/// How many pages are pinned, left loose and left as the checkout's tabs.
const PINNED: usize = 3;
const LOOSE: usize = 4;
const TABS: usize = 18;
/// The least a tab on the rail is across, however many there are.
const LEAST: Pixels = px(120.);

/// `count` pages of `kind`, by their addresses and titles, as long as a docs page's.
fn pages(kind: &str, count: usize) -> Vec<(String, String)> {
    (0..count)
        .map(|at| {
            let address = format!("https://{kind}{at}.example.com/");
            (address, format!("Create a forwarder · {kind} {at}"))
        })
        .collect()
}

/// Where the rail's tabs were drawn, the loose pages' and then the checkout's, in order.
fn drawn_tabs(drawn: &Drawn) -> Result<Vec<Bounds<Pixels>>> {
    let (loose, tabs) = drawn.cx.read(|cx| {
        let workspace = &drawn.shell.read(cx).workspace;
        let tabs = workspace.branch().map_or(0, |unit| unit.tabs().len());
        (workspace.loose().len(), tabs)
    });
    let loose = (0..loose).map(|at| format!("rail-unpinned-{at}"));
    let tabs = (0..tabs).map(|at| format!("rail-tab-{at}"));
    loose.chain(tabs).map(|name| bounds(&name)).collect()
}

/// That no tab is drawn over the next one, nor narrowed to less than `LEAST` across.
fn apart(tabs: &[Bounds<Pixels>]) -> Result<()> {
    if let Some(narrow) = tabs.iter().find(|tab| tab.size.width < LEAST) {
        return Err(format!("a tab is {} across, narrower than {LEAST}", narrow.size.width));
    }
    match tabs.windows(2).find(|pair| pair[0].right() > pair[1].left()) {
        Some(pair) => Err(format!(
            "a tab ends at {} past the next's start at {}",
            pair[0].right(),
            pair[1].left()
        )),
        None => Ok(()),
    }
}

/// The crowded rail as it opens, at its start, then scrolled to its end.
pub fn crowded(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    let opened = [pages("pinned", PINNED), pages("loose", LOOSE), pages("tab", TABS)];
    start(drawn, opened)?;
    let saved = save_with(drawn, "rail-crowded-dark", Part::Rail)?;
    apart(&drawn_tabs(drawn)?)?;
    said.push(format!(
        "the rail crowded, {LOOSE} loose pages and {TABS} tabs, none narrowed or over another: {saved}"
    ));
    let (strip, pill) = (bounds("rail-strip")?, bounds("rail-pinned")?);
    drawn.scroll_at(strip.center(), point(px(0.), px(-10_000.)))?;
    settle(drawn)?;
    if bounds("rail-pinned")? != pill || pill.right() > strip.left() {
        return Err(format!("scrolled, the pinned pages' pill left {pill:?} or is under the strip"));
    }
    let tabs = drawn_tabs(drawn)?;
    apart(&tabs)?;
    let last = tabs.last().ok_or("the rail has no tabs")?;
    if last.right() > strip.right() || last.left() < strip.left() {
        return Err(format!(
            "scrolled to its end, the last tab at {last:?} is out of the strip at {strip:?}"
        ));
    }
    said.push(format!(
        "scrolled along by a wheel, the last tab in sight and the pinned pages where they were: {}",
        save_with(drawn, "rail-crowded-scrolled-dark", Part::Rail)?
    ));
    Ok(())
}
