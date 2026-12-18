//! The other host away and back (RA-E-07, RA-E-08), and there again in the next run (RA-E-09):
//! the window's link to it says how it stands, and its projects and tabs stay.

use super::{has_line, run_line, screen_until, terminal_in};
use crate::hosts::{Host, Hosts, Link};
use crate::place::{HostId, Seat};
use crate::visual::Drawn;
use crate::visual::lane::{Lane, Ran, Step};

/// How the window's link to `host` stands now, in the words for it: none while it's online.
fn standing(drawn: &Drawn, host: HostId) -> Option<String> {
    drawn.cx.read(|cx| {
        let link = Hosts::global(cx).get(&host).and_then(Host::link)?;
        link.said().map(|said| said.words)
    })
}

/// The tabs of the project `id`'s checkouts, each by the kinds of its panes.
fn tabs_of(drawn: &Drawn, id: &Seat) -> Vec<String> {
    let shell = drawn.shell.clone();
    drawn.cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let Some(at) = workspace.project_at(id) else {
            return Vec::new();
        };
        (workspace.projects[at].branches.iter())
            .flat_map(|unit| {
                let name = unit.title(None);
                (unit.tabs().iter()).map(move |tab| {
                    let kinds: Vec<String> =
                        (tab.panes().iter()).map(|pane| format!("{:?}", pane.kind())).collect();
                    format!("{name}: {}", kinds.join(" + "))
                })
            })
            .collect()
    })
}

/// RA-E-07: the other host's gateway stopped from outside: its link is "Reconnecting", then
/// "Offline", and its projects and tabs stay.
pub fn offline(lane: &mut Lane, _: &Step) -> Ran {
    let member = lane.member()?;
    let project = lane.project_on(member)?;
    let before = tabs_of(&lane.drawn, &project);
    lane.saw_all("tabs before", &before);
    let mut said: Vec<String> = Vec::new();
    let mut heard = |drawn: &mut Drawn| {
        let now = standing(drawn, member).unwrap_or_else(|| "(nothing)".to_owned());
        if said.last() != Some(&now) {
            said.push(now);
        }
    };
    let name = lane.plan.host.clone();
    let asked = format!("Stop {name}'s gateway, then write control/RA-E-07.go");
    lane.outside_watching("RA-E-07", &asked, &mut heard)?;
    lane.until(&format!("{name}'s link to be Offline"), |drawn| {
        heard(drawn);
        Ok(standing(drawn, member).as_deref() == Some("Offline"))
    })?;
    lane.saw_all("the link was, in turn", &said);
    let words = lane.sidebar_words();
    lane.saw_all("sidebar", &words);
    let after = tabs_of(&lane.drawn, &project);
    lane.saw_all("tabs after", &after);
    let reconnecting = said.iter().position(|word| word == "Reconnecting");
    let offline = said.iter().position(|word| word == "Offline");
    let in_turn = reconnecting.zip(offline).is_some_and(|(first, then)| first < then);
    lane.expect(in_turn, "\"Reconnecting\" then \"Offline\"")?;
    lane.expect(after == before, "its tabs as they were")?;
    let listed = words.iter().any(|word| word.contains(&lane.plan.project));
    lane.expect(listed, "its project still listed")?;
    Ok(format!("\"{}\"; projects and {} tabs stayed", said.join("\", then \""), after.len()))
}

/// RA-E-08: the other host's gateway started again from outside: its link is online again, and
/// its terminal works again.
pub fn back(lane: &mut Lane, step: &Step) -> Ran {
    let member = lane.member()?;
    let project = lane.project_on(member)?;
    let name = lane.plan.host.clone();
    let asked = format!("Start {name}'s gateway again, then write control/RA-E-08.go");
    lane.outside("RA-E-08", &asked)?;
    lane.until(&format!("{name}'s link to be online"), |drawn| {
        Ok(drawn.cx.read(|cx| {
            Hosts::global(cx).get(&member).and_then(Host::link) == Some(Link::Online)
        }))
    })?;
    lane.saw(format!("{name}'s link is online"));
    lane.select_main(&project)?;
    terminal_in(lane, &project)?;
    let marker = step.marker();
    run_line(lane, &format!("echo {marker}"))?;
    let screen = screen_until(lane, "the terminal to answer", |screen| has_line(screen, &marker))?;
    lane.saw_all("screen", &super::lines_of(&screen));
    Ok(format!("online again; the terminal echoed {marker}"))
}

/// RA-E-09, in a run after the app was quit: the project on the other host and its tabs there
/// are back.
pub fn came_back(lane: &mut Lane, _: &Step) -> Ran {
    let member = lane.member()?;
    let project = lane.project_on(member)?;
    let name = lane.plan.host.clone();
    lane.until("the project's checkouts and tabs back", |drawn| {
        Ok(!tabs_of(drawn, &project).is_empty())
    })?;
    let words = lane.sidebar_words();
    lane.saw_all("sidebar", &words);
    let tabs = tabs_of(&lane.drawn, &project);
    lane.saw_all("tabs", &tabs);
    Ok(format!("{} on {name} and {} tabs back", lane.plan.project, tabs.len()))
}
