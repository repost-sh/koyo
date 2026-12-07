//! The other host away and back in the sidebar (RA-E-07, RA-E-08), and there again in the next
//! run (RA-E-09): its heading says how it stands, and its projects and tabs stay.

use super::{has_line, run_line, screen_until, terminal_in};
use crate::place::{HostId, WorktreeId};
use crate::visual::Drawn;
use crate::visual::lane::{Lane, Ran, Step};

/// What `host`'s section says beside its name now.
fn standing(drawn: &Drawn, host: HostId) -> Option<String> {
    drawn.heading_of(host)?.1
}

/// The tabs of the project `id`'s checkouts, each by the kinds of its panes.
fn tabs_of(drawn: &Drawn, id: &WorktreeId) -> Vec<String> {
    let shell = drawn.shell.clone();
    drawn.cx.read(|cx| {
        let shell = shell.read(cx);
        let Some(at) = shell.workspace.project_index(id) else {
            return Vec::new();
        };
        (shell.workspace.projects[at].branches.iter())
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

/// RA-E-07: the other host's gateway stopped from outside: its heading says "Reconnecting…",
/// then "Offline", and its projects and tabs stay.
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
    lane.until(&format!("{name}'s heading to say Offline"), |drawn| {
        heard(drawn);
        Ok(standing(drawn, member).as_deref() == Some("Offline"))
    })?;
    lane.saw_all("the heading said, in turn", &said);
    let words = lane.sidebar_words();
    lane.saw_all("sidebar", &words);
    let after = tabs_of(&lane.drawn, &project);
    lane.saw_all("tabs after", &after);
    let reconnecting = said.iter().position(|word| word == "Reconnecting…");
    let offline = said.iter().position(|word| word == "Offline");
    let in_turn = reconnecting.zip(offline).is_some_and(|(first, then)| first < then);
    lane.expect(in_turn, "\"Reconnecting…\" then \"Offline\" beside the name")?;
    lane.expect(after == before, "its tabs as they were")?;
    let listed = words.iter().any(|word| word.contains(&lane.plan.project));
    lane.expect(listed, "its project still listed")?;
    Ok(format!("\"{}\"; projects and {} tabs stayed", said.join("\", then \""), after.len()))
}

/// RA-E-08: the other host's gateway started again from outside: the heading clears, and its
/// terminal works again.
pub fn back(lane: &mut Lane, step: &Step) -> Ran {
    let member = lane.member()?;
    let project = lane.project_on(member)?;
    let name = lane.plan.host.clone();
    let asked = format!("Start {name}'s gateway again, then write control/RA-E-08.go");
    lane.outside("RA-E-08", &asked)?;
    lane.until(&format!("{name}'s heading to clear"), |drawn| {
        Ok(standing(drawn, member).is_none())
    })?;
    lane.saw(format!("{name}'s heading says nothing beside the name"));
    lane.select_main(&project)?;
    terminal_in(lane, &project)?;
    let marker = step.marker();
    run_line(lane, &format!("echo {marker}"))?;
    let screen = screen_until(lane, "the terminal to answer", |screen| has_line(screen, &marker))?;
    lane.saw_all("screen", &super::lines_of(&screen));
    Ok(format!("the heading cleared; the terminal echoed {marker}"))
}

/// RA-E-09, in a run after the app was quit: the other host's section, its project and its
/// tabs are back.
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
    let headed = lane.drawn.heading_of(member).is_some_and(|(heading, _)| heading == name);
    lane.expect(headed, format!("a section headed {name}"))?;
    Ok(format!("{name}'s section, {} and {} tabs back", lane.plan.project, tabs.len()))
}
