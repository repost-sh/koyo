//! **Move to** in a worktree's menu (`docs/cloud.md` 6.4, `docs/hosts.md` 6.2): "This Mac" when
//! the work is elsewhere, then **Cloud**, a submenu of the person's Linux servers but the one the
//! work is on, as New Worktree's **Server** lists them (`servers`). A host that can't take the
//! work is dimmed with why, beside its name. With no server, Cloud itself is dimmed with where to
//! add one; with none but the one the work is on, it's left out. A Mac host is never offered
//! (C2). A main checkout has none.

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{App, NoAction};

use super::MoveWorktreeTo;
use super::servers::{NO_SERVER, servers, why};
use crate::hosts::Hosts;
use crate::model::BranchUnit;
use crate::place::{HostId, WorktreeId};

/// What **Move to** lists: an entry, or **Cloud**, a submenu of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Entry(Entry),
    Cloud(Vec<Entry>),
}

impl Item {
    /// Whether it moves the work somewhere, or a server under it does.
    pub(crate) fn moves_the_work(&self) -> bool {
        match self {
            Item::Entry(entry) => entry.to.is_some(),
            Item::Cloud(servers) => servers.iter().any(|server| server.to.is_some()),
        }
    }
}

/// One of **Move to**'s entries, as it reads: a host by its name, "buildbox", which it moves the
/// work to; or dimmed, with why beside the name, "vault · Not ready for Cloud: its containers get
/// no network.", which moves nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub label: String,
    /// The host it moves the work to; none while it's dimmed.
    pub to: Option<HostId>,
}

impl Entry {
    /// The host `id`, called `name`, dimmed while it can't take the work, as `why` says.
    fn host(name: &str, id: HostId, why: Option<String>) -> Self {
        match why {
            Some(why) => Entry {
                label: format!("{name} · {why}"),
                to: None,
            },
            None => Entry {
                label: name.to_owned(),
                to: Some(id),
            },
        }
    }

    /// `menu` with it at its end, moving the worktree `worktree` where it moves the work.
    fn added_to(self, menu: NativeMenu, worktree: &WorktreeId) -> NativeMenu {
        match self.to {
            Some(to) => menu.menu(self.label, Box::new(MoveWorktreeTo(worktree.clone(), to))),
            None => menu.menu_with_disabled(self.label, true, Box::new(NoAction)),
        }
    }
}

/// What **Move to** lists for a worktree on `from`: this Mac when the work is elsewhere, then
/// Cloud's servers but `from`; Cloud dimmed with where to add a server while the person has
/// none, and left out with none but `from`. Nothing when the pool doesn't list `from`, which no
/// move then starts from.
pub(crate) fn destinations(from: &HostId, cx: &App) -> Vec<Item> {
    let pool = Hosts::global(cx);
    let Some(source) = pool.get(from) else {
        return Vec::new();
    };
    let mut listed = Vec::new();
    if !from.is_this() {
        let this_mac = Entry::host("This Mac", HostId::This, why(source, pool.this(), cx));
        listed.push(Item::Entry(this_mac));
    }
    let servers = servers(from, cx);
    if servers.is_empty() {
        let cloud = Entry {
            label: format!("Cloud · {NO_SERVER}"),
            to: None,
        };
        listed.push(Item::Entry(cloud));
        return listed;
    }
    let others: Vec<Entry> = (servers.into_iter())
        .filter(|server| server.id != *from)
        .map(|server| Entry::host(&server.name, server.id, server.why))
        .collect();
    if !others.is_empty() {
        listed.push(Item::Cloud(others));
    }
    listed
}

/// **Move to**, for the worktree `unit`, with what it lists there, This Mac and Cloud apart:
/// none for a main checkout, nor in a pool that doesn't list its host.
pub(crate) fn move_to(unit: &BranchUnit, cx: &App) -> Option<NativeMenu> {
    if unit.is_main() {
        return None;
    }
    let destinations = destinations(&unit.host, cx);
    if destinations.is_empty() {
        return None;
    }
    let listed = destinations.into_iter().enumerate();
    let menu = listed.fold(NativeMenu::new(), |menu, (at, item)| {
        let menu = if at == 0 { menu } else { menu.separator() };
        match item {
            Item::Entry(entry) => entry.added_to(menu, &unit.id),
            Item::Cloud(servers) => {
                let cloud = (servers.into_iter())
                    .fold(NativeMenu::new(), |cloud, entry| entry.added_to(cloud, &unit.id));
                menu.submenu("Cloud", cloud)
            }
        }
    });
    Some(menu)
}

#[cfg(test)]
mod tests;
