//! The pages that are no checkout's on the top rail (`docs/sidebar.md` 1, 11), drawn as a person
//! uses them: the pinned pages' pill, the space's loose pages as tabs and the hairline before the
//! checkout's tabs, a checkout's tab shown and then a pinned page; a page's tab in hand over the
//! pill, the buttons making room for it where it would land, and let go there; and with none
//! pinned, the zone that says where one goes, its × under the pointer, and, put away, back for a
//! page's tab in hand. Each saved whole, and the rail again larger.

use gpui_kit::{Modifiers, Pixels, Point, point, px};
use koyo_agent::model::Status;

use super::acts::{Part, hear, save_with, settle};
use super::pins::{carry, let_go, middle, remove_pins, take_up};
use super::web_page;
use crate::model::Win;
use crate::place::Seat;
use crate::settings::{self, Tabs};
use crate::theme::UseDarkTheme;
use crate::visual::{Drawn, Result, checkout, noted};

/// The pages pinned, opened in the space and left as the checkout's tabs: their addresses and
/// titles.
const PINNED: [(&str, &str); 3] = [
    ("https://mail.example.com/inbox", "Inbox"),
    ("https://calendar.example.com/week", "Calendar"),
    ("https://github.com/pulls", "Pull requests"),
];
const LOOSE: [(&str, &str); 2] = [
    ("https://news.example.com/", "News"),
    ("https://maps.example.com/", "Maps"),
];
const TABS: [(&str, &str); 2] = [
    ("https://docs.example.com/guide", "Guide"),
    ("http://localhost:3000/", "App"),
];

/// Where the checkout's tab titled `title` was drawn in the rail, by its middle.
fn tab_titled(drawn: &Drawn, title: &str) -> Result<Point<Pixels>> {
    let at = drawn.cx.read(|cx| {
        let unit = drawn
            .shell
            .read(cx)
            .shared
            .read(cx)
            .workspace
            .branch(Win::Main)?;
        (unit.tabs().iter()).position(|tab| tab.first().title.as_ref() == title)
    });
    middle(&format!("rail-tab-{}", at.ok_or_else(|| format!("no tab is titled {title}"))?))
}

/// The pinned pages and the space's loose pages, by their titles, in order.
fn listed(drawn: &Drawn) -> (Vec<String>, Vec<String>) {
    drawn.cx.read(|cx| {
        let workspace = &drawn.shell.read(cx).shared.read(cx).workspace;
        let title = |tab: &crate::model::Tab| tab.first().title.to_string();
        let pinned = workspace.pinned().iter().map(|pinned| title(&pinned.tab));
        let loose = workspace
            .loose(Win::Main)
            .into_iter()
            .map(|page| title(&page.tab));
        (pinned.collect(), loose.collect())
    })
}

/// The pages `start` opens, by their addresses and titles: those pinned, those left loose and
/// those left as the checkout's tabs.
pub(super) type Opened = [Vec<(String, String)>; 3];

/// The tabs on the top rail, dark, on this checkout's project in the first space, with none
/// pinned or loose but the pages `opened` says, the last of the checkout's tabs shown.
pub(super) fn start(drawn: &mut Drawn, opened: Opened) -> Result<()> {
    let [to_pin, to_loosen, to_keep] = opened;
    let (shell, root) = (drawn.shell.clone(), checkout()?);
    drawn.cx.update(|cx| {
        cx.dispatch_action(&UseDarkTheme);
        settings::update(cx, |settings| {
            settings.tabs = Tabs::TopRail;
            settings.pinned_zone_dismissed = false;
        });
        shell.update(cx, |shell, cx| {
            let by = shell.win;
            let shown = shell.shared.update(cx, |shared, cx| {
                shared.show_space(0, cx);
                let seat = Seat::here(&root);
                if let Some(project) = shared.workspace.project_at(&seat) {
                    shared.select_project(project, cx);
                    shared.workspace.select_at(by, &seat);
                }
                remove_pins(shared, cx);
                let loose: Vec<u64> = (shared.workspace.loose(Win::Main).iter())
                    .map(|page| page.key())
                    .collect();
                for key in loose {
                    shared.close_loose(key, cx);
                }
                let mut opened = |(address, title): (String, String)| {
                    let tab = web_page(&address, &title);
                    let key = tab.first().id;
                    shared.workspace.push_tab(by, tab);
                    key
                };
                let pinned: Vec<u64> = to_pin.into_iter().map(&mut opened).collect();
                let loose: Vec<u64> = to_loosen.into_iter().map(&mut opened).collect();
                for tab in to_keep {
                    opened(tab);
                }
                for key in pinned {
                    shared.pin_tab_of(key, usize::MAX, cx);
                }
                for key in loose {
                    shared.loosen_tab_of(by, key, usize::MAX, cx);
                }
                cx.notify();
                let (project, branch, _) = shared.workspace.shown_tab(by)?;
                let last = (shared.workspace.branch(by)).map_or(0, |unit| unit.tabs().len() - 1);
                Some((project, branch, last))
            });
            if let Some((project, branch, last)) = shown {
                shell.pick_tab(project, branch, last, cx);
            }
        });
    });
    settle(drawn)
}

/// The rail with the pinned pages' pill, the loose pages and the hairline before the
/// checkout's tabs, one of those shown; then the first pinned page picked, its button lit.
fn rail(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    said.push(format!(
        "on the rail, pinned and loose {:?}, a checkout's tab shown: {}",
        listed(drawn),
        save_with(drawn, "rail-dark", Part::Rail)?
    ));
    let window = drawn.window;
    drawn
        .cx
        .simulate_click(window, middle("rail-pinned-0")?, Modifiers::default());
    settle(drawn)?;
    said.push(format!(
        "the first pinned page picked, its button lit: {}",
        save_with(drawn, "rail-pinned-shown-dark", Part::Rail)?
    ));
    Ok(())
}

/// A page's tab of the checkout taken off the rail and brought over the pill between the first
/// two buttons: they make room for it there, the slot lit; let go, it's pinned there.
fn landing(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    take_up(drawn, tab_titled(drawn, TABS[0].1)?)?;
    let between = middle("rail-pinned-1")?;
    for _ in 0..3 {
        carry(drawn, between)?;
    }
    said.push(format!(
        "a page's tab in hand over the pill, between the first two buttons: {}",
        save_with(drawn, "rail-tab-landing-dark", Part::Rail)?
    ));
    let_go(drawn, between)?;
    said.push(format!(
        "let go there, it's pinned second: {:?}; {}",
        listed(drawn).0,
        save_with(drawn, "rail-tab-landed-dark", Part::Rail)?
    ));
    Ok(())
}

/// A chat among the checkout's tabs, with subagents and something for the person: its tab's sign.
fn chat_tab(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    let root = checkout()?;
    hear(drawn, ("0002", &root), (Status::Working, 3, 0), true);
    settle(drawn)?;
    said.push(format!(
        "a chat's tab, its subagents at work and something for the person: {}",
        save_with(drawn, "rail-chat-dark", Part::Rail)?
    ));
    hear(drawn, ("0002", &root), (Status::Idle, 0, 0), false);
    settle(drawn)
}

/// Every pin removed: the zone in the pill's place, then its × under the pointer; put away, it's
/// back while a page's tab is in hand, saying to let it go there.
fn zone(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    let (shell, window) = (drawn.shell.clone(), drawn.window);
    drawn
        .cx
        .update(|cx| shell.update(cx, |shell, cx| shell.shared.update(cx, remove_pins)));
    settle(drawn)?;
    said.push(format!(
        "none pinned, the zone in the pill's place: {}",
        save_with(drawn, "rail-zone-dark", Part::Rail)?
    ));
    let zone = noted("rail-pinned").ok_or("the zone isn't drawn")?;
    let end = point(zone.right() - px(14.), zone.center().y);
    (drawn.cx).simulate_mouse_move(window, end, None, Modifiers::default());
    settle(drawn)?;
    said.push(format!(
        "the pointer on the zone, its × shown: {}",
        save_with(drawn, "rail-zone-hovered-dark", Part::Rail)?
    ));
    drawn.cx.simulate_click(window, end, Modifiers::default());
    settle(drawn)?;
    let put_away = drawn.cx.read(|cx| settings::get(cx).pinned_zone_dismissed);
    said.push(format!(
        "its × pressed, put away ({put_away}): {}",
        save_with(drawn, "rail-zone-put-away-dark", Part::Rail)?
    ));
    let tab = tab_titled(drawn, TABS[1].1)?;
    take_up(drawn, tab)?;
    said.push(format!(
        "a page's tab in hand, the zone back for it: {}",
        save_with(drawn, "rail-zone-tab-in-hand-dark", Part::Rail)?
    ));
    carry(drawn, tab)?;
    let_go(drawn, tab)
}

/// The pages that are no checkout's on the top rail, from several to none.
pub fn rail_pages(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    let owned = |pages: &[(&str, &str)]| {
        let pages = pages.iter().map(|(address, title)| ((*address).to_owned(), (*title).to_owned()));
        pages.collect()
    };
    start(drawn, [owned(&PINNED), owned(&LOOSE), owned(&TABS)])?;
    rail(drawn, said)?;
    chat_tab(drawn, said)?;
    landing(drawn, said)?;
    zone(drawn, said)
}
