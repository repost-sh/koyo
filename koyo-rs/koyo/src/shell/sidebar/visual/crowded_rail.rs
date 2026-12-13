//! The top rail crowded (`docs/sidebar.md` 1): pages pinned, and more loose pages and checkout's
//! tabs than the rail has room for at their widest. A few more than that, and they narrow to fit,
//! none over another; many more, and they narrow to half their widest and the strip scrolls along
//! by a wheel to its end, its last tab in sight and the pinned pages' pill where it was.

use gpui_kit::{Bounds, Pixels, point, px};

use super::acts::{Part, save_with, settle};
use super::pins::bounds;
use super::rail::start;
use crate::model::Win;
use crate::shell::top_rail::TAB_LEAST;
use crate::visual::{Drawn, Result};

/// How many pages are pinned.
const PINNED: usize = 3;
/// How many loose pages and checkout's tabs narrow to fit.
const NARROWED: (usize, usize) = (2, 4);
/// How many loose pages and checkout's tabs are more than fit, however narrow.
const CROWDED: (usize, usize) = (4, 18);

/// `count` pages of `kind`, by their addresses and titles, as long as a docs page's.
fn pages(kind: &str, count: usize) -> Vec<(String, String)> {
    (0..count)
        .map(|at| {
            let address = format!("https://{kind}{at}.example.com/");
            (address, format!("Create a forwarder · {kind} {at}"))
        })
        .collect()
}

/// The rail with `PINNED` pages pinned, and `loose` loose pages and `tabs` checkout's tabs only.
fn open(drawn: &mut Drawn, (loose, tabs): (usize, usize)) -> Result<()> {
    let shell = drawn.shell.clone();
    drawn.cx.update(|cx| {
        shell.update(cx, |shell, cx| {
            let by = shell.win;
            shell.shared.update(cx, |shared, _| {
                let Some((project, branch, _)) = shared.workspace.shown_tab(by) else {
                    return;
                };
                while shared.workspace.close_tab(project, branch, 0).is_some() {}
            });
        });
    });
    let opened = [pages("pinned", PINNED), pages("loose", loose), pages("tab", tabs)];
    start(drawn, opened)
}

/// Where the rail's tabs were drawn, the loose pages' and then the checkout's, in order.
fn drawn_tabs(drawn: &Drawn) -> Result<Vec<Bounds<Pixels>>> {
    let (loose, tabs) = drawn.cx.read(|cx| {
        let workspace = &drawn.shell.read(cx).shared.read(cx).workspace;
        let tabs = workspace
            .branch(Win::Main)
            .map_or(0, |unit| unit.tabs().len());
        (workspace.loose(Win::Main).len(), tabs)
    });
    let loose = (0..loose).map(|at| format!("rail-unpinned-{at}"));
    let tabs = (0..tabs).map(|at| format!("rail-tab-{at}"));
    loose.chain(tabs).map(|name| bounds(&name)).collect()
}

/// That no tab is drawn over the next one, each as wide as `width` says.
fn apart(tabs: &[Bounds<Pixels>], width: impl Fn(Pixels) -> bool) -> Result<()> {
    if let Some(tab) = tabs.iter().find(|tab| !width(tab.size.width)) {
        return Err(format!("a tab is {} across", tab.size.width));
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

/// That the last of `tabs` is in sight in the strip, drawn at `strip` before it's scrolled: the
/// strip notes where it's drawn as far along as it's scrolled.
fn last_in_sight(tabs: &[Bounds<Pixels>], strip: Bounds<Pixels>) -> Result<()> {
    let last = tabs.last().ok_or("the rail has no tabs")?;
    if last.right() > strip.right() || last.left() < strip.left() {
        return Err(format!("the last tab at {last:?} is out of the strip at {strip:?}"));
    }
    Ok(())
}

/// A few more tabs than the rail has room for at their widest: they narrow to fit, all in sight.
fn narrowed(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    open(drawn, NARROWED)?;
    let saved = save_with(drawn, "rail-narrowed-dark", Part::Rail)?;
    let tabs = drawn_tabs(drawn)?;
    apart(&tabs, |width| width >= px(TAB_LEAST) && width < px(2. * TAB_LEAST))?;
    last_in_sight(&tabs, bounds("rail-strip")?)?;
    said.push(format!("a few more tabs than fit, narrowed, all in sight: {saved}"));
    Ok(())
}

/// Many more tabs than the rail has room for: each as narrow as it goes, the strip scrolled along
/// to its end, the pinned pages' pill where it was.
fn crowded(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    open(drawn, CROWDED)?;
    let saved = save_with(drawn, "rail-crowded-dark", Part::Rail)?;
    apart(&drawn_tabs(drawn)?, |width| width == px(TAB_LEAST))?;
    said.push(format!("many more tabs than fit, each as narrow as it goes: {saved}"));
    let (strip, pill) = (bounds("rail-strip")?, bounds("rail-pinned")?);
    drawn.scroll_at(strip.center(), point(px(0.), px(-10_000.)))?;
    settle(drawn)?;
    let tabs = drawn_tabs(drawn)?;
    apart(&tabs, |width| width == px(TAB_LEAST))?;
    last_in_sight(&tabs, strip)?;
    if bounds("rail-pinned")? != pill || pill.right() > strip.left() {
        return Err(format!("scrolled, the pinned pages' pill left {pill:?} or is under the strip"));
    }
    said.push(format!(
        "scrolled along by a wheel, the last tab in sight and the pinned pages where they were: {}",
        save_with(drawn, "rail-crowded-scrolled-dark", Part::Rail)?
    ));
    Ok(())
}

/// The rail with a few more tabs than fit, then many more.
pub fn crowded_rail(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    narrowed(drawn, said)?;
    crowded(drawn, said)
}
