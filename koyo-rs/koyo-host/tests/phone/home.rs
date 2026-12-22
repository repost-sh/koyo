//! The home as the phone's core makes it of what it follows: a Mac's projects listed in the spaces
//! of its sidebar and its sessions as its tabs arrange them from the first home handed on, which
//! never comes before every part it's made of answered; and from then on never a home that isn't
//! so arranged, nor a worktree's layout dropped, whatever happens to the Mac: its app quitting and
//! coming back, the Mac out of reach and back, each worktree's layout and the home kept as the Mac
//! said them last until it says them again, and its changes coming once it does. One host being
//! called holds back no other's changes (`two`); and a phone starting with its Mac out of reach
//! shows the home it kept at once (`kept`).

use std::path::{Path, PathBuf};

use koyo_gateway_control::DeviceId;
use koyo_phone::{
    Answer, DeviceState, Home, HomeRow, Request, Service, ServiceState, State, Update,
};
use koyo_workspace_control::WorktreeId;

use super::host::Host;
use super::mac::MacApp;
use super::scratch::scratch;
use super::settings::sidebar;
use super::{TestPhone, WAIT, homes, standing, stands, started};

mod kept;
mod two;

/// The Mac `alpha` with its project `koyo` in the first space of its sidebar, `Work`, and a
/// terminal its app shows in a tab of its own, opened by another phone, by its handle; and the
/// phone joined after all that, following the home on it. Its fields drop in their order, the host
/// last, which ends the terminal.
struct Arranged {
    handle: String,
    phone: TestPhone,
    /// The Mac's app, while it runs.
    mac: Option<MacApp>,
    host: DeviceId,
    project: PathBuf,
    worktree: WorktreeId,
    alpha: Host,
}

impl Arranged {
    fn new() -> Arranged {
        Arranged::followed_by(TestPhone::new())
    }

    /// The home `phone`, which is in no pool yet, follows.
    fn followed_by(phone: TestPhone) -> Arranged {
        let alpha = started("alpha");
        let project = alpha.project("koyo").unwrap();
        let worktree = alpha.checkout(&project).unwrap();
        let key = alpha.key(&project).unwrap();
        let mac = MacApp::start(&alpha.data(), &project, &worktree).unwrap();
        mac.lists(sidebar(&project, &worktree, &key));
        let host = alpha.device().unwrap();
        let by = TestPhone::new();
        by.join(&alpha);
        let opening = Request::OpenTerminal {
            host,
            worktree: project.clone(),
        };
        let Answer::Terminal(terminal) = by.phone().request(opening).unwrap() else {
            panic!("no terminal opened");
        };
        mac.show_first(&terminal.handle.0);
        phone.join(&alpha);
        assert_eq!(phone.phone().request(Request::Home { host }), Ok(Answer::Done));
        Arranged {
            handle: terminal.handle.0,
            phone,
            mac: Some(mac),
            host,
            project,
            worktree,
            alpha,
        }
    }

    /// The first home, which it checks is whole.
    fn first(&self) -> Home {
        let first = self.phone.until("the first home", |update| homes::of(update).cloned());
        assert!(self.whole(&first), "a home came before all it's made of answered: {first:#?}");
        first
    }

    /// Whether `home` is whole as the Mac lists it: the project in the space `Work` the Mac shows,
    /// and the terminal on a row of its own, as the Mac's tab of it is, which offers to move it
    /// back in the worktree's terminal group.
    fn whole(&self, home: &Home) -> bool {
        let work = home.spaces.iter().find(|space| space.name.as_deref() == Some("Work"));
        let in_work = work.is_some_and(|work| {
            work.shown
                && (work.projects.iter()).any(|listed| {
                    (listed.worktrees.iter())
                        .any(|worktree| worktree.worktree.checkout.path == self.project)
                })
        });
        let in_its_tab = (homes::sessions(home).into_iter())
            .any(|(session, to_group)| homes::is_terminal(session, &self.handle) && to_group);
        in_work && in_its_tab
    }

    /// Updates until one where `holds` gives something, which it returns, each home among them
    /// whole and the worktree's layout never dropped.
    fn whole_until<T>(&self, what: &str, holds: impl Fn(&Update) -> Option<T>) -> T {
        self.phone.until(what, |update| {
            if let Some(home) = homes::of(update) {
                assert!(self.whole(home), "a home came that isn't whole, {what}: {home:#?}");
            }
            if let Update::Layout { worktree, layout, .. } = update {
                let dropped = *worktree == self.worktree && layout.is_none();
                assert!(!dropped, "the worktree's layout was dropped, {what}");
            }
            holds(update)
        })
    }

    /// Updates until the home lists the project at `path`, each home among them whole.
    fn until_listed(&self, what: &str, path: &Path) {
        self.whole_until(what, |update| homes::at(homes::of(update)?, path).map(drop));
    }
}

/// How `home` is arranged, a line for each row: its space, by its name and whether it's shown, its
/// project, its worktree, the sessions it holds, whether it's a tab's, and whether it offers the
/// move back in the terminal group; and a line for each space and each host.
fn arrangement(home: &Home) -> Vec<String> {
    let mut lines = Vec::new();
    for space in &home.spaces {
        lines.push(format!("space {:?} {}", space.name, space.shown));
        for project in &space.projects {
            for worktree in &project.worktrees {
                for row in &worktree.rows {
                    let (tab, sessions, to_group) = match row {
                        HomeRow::Tab(tab) => (true, tab.sessions.iter().collect(), false),
                        HomeRow::Session { session, to_group } => {
                            (false, vec![session], to_group.is_some())
                        }
                    };
                    let named: Vec<&str> = sessions.into_iter().map(homes::named).collect();
                    let at = &worktree.worktree.checkout.id;
                    lines.push(format!("{} {at} {tab} {named:?} {to_group}", project.name));
                }
            }
        }
    }
    lines.extend(home.hosts.iter().map(|host| format!("host {}", host.key)));
    lines
}

/// Whether `state` has the app of `host` stand as `stands`.
fn app(state: &State, host: DeviceId, stood: &ServiceState) -> bool {
    stands(state, host, Service::App).as_ref() == Some(stood)
}

/// The state `update` hands on where `holds` holds.
fn state_where(update: &Update, holds: impl Fn(&State) -> bool) -> Option<()> {
    match update {
        Update::State(state) if holds(state) => Some(()),
        _ => None,
    }
}

#[test]
fn no_home_comes_before_every_part_answered_projects_in_their_spaces_and_sessions_in_their_tabs() {
    let arranged = Arranged::new();
    let first = arranged.first();
    assert!(first.hosts.iter().any(|listed| listed.key == arranged.host), "the host unlisted");
}

#[test]
fn a_macs_app_quitting_and_coming_back_leaves_the_home_whole_and_its_changes_come() {
    let mut arranged = Arranged::new();
    arranged.first();
    let host = arranged.host;
    let quit = arranged.mac.take().unwrap().quit();
    arranged.whole_until("the Mac's app gone", |update| {
        state_where(update, |state| app(state, host, &ServiceState::Offline))
    });
    let tabs = |update: &Update| match update {
        Update::Layout {
            worktree,
            layout: Some(layout),
            ..
        } if *worktree == arranged.worktree => Some(layout.tabs.len()),
        _ => None,
    };
    arranged.mac = Some(quit.reopen().unwrap());
    arranged.whole_until("the Mac's app back", |update| {
        state_where(update, |state| app(state, host, &ServiceState::Online))
    });
    arranged.mac.as_ref().unwrap().show_group();
    let four = arranged.whole_until("the tab the Mac's app opened once back", |update| {
        tabs(update).filter(|count| *count == 4)
    });
    assert_eq!(four, 4, "the Mac's three tabs and the one it opened");
}

#[test]
fn a_macs_app_that_comes_back_is_followed_again_long_before_the_phone_would_try_it() {
    let seed = koyo_gateway_control::random().unwrap();
    let mut arranged = Arranged::followed_by(TestPhone::beating(WAIT * 20, seed, scratch("phone")));
    arranged.first();
    let mac = arranged.mac.take().unwrap().quit().reopen().unwrap();
    assert!(mac.answered("tab_list", WAIT).is_some(), "the phone didn't follow the tabs again");
    arranged.mac = Some(mac);
}

#[test]
fn a_mac_out_of_reach_leaves_the_home_whole_and_once_back_its_changes_come() {
    let arranged = Arranged::new();
    arranged.first();
    let host = arranged.host;
    let port = arranged.alpha.port().unwrap();
    arranged.alpha.stop_gateway().unwrap();
    arranged.whole_until("the Mac out of reach", |update| {
        state_where(update, |state| standing(state, host) == Some(DeviceState::Offline))
    });
    arranged.alpha.start_gateway(port).unwrap();
    arranged.whole_until("the Mac back", |update| {
        state_where(update, |state| standing(state, host) == Some(DeviceState::Connected))
    });
    let site = arranged.alpha.project("site").unwrap();
    arranged.until_listed("the project the Mac added once back", &site);
}
