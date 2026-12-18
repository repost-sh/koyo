//! The sidebar's rows as they read (`docs/hosts.md` 6.1): each project of the space shown, and
//! under it each worktree's row, its branch in words, "checkout" after a main one, and after a
//! worktree on another host that host's name and how its link stands (`Hosts::on_row`).

use super::super::drive::wait_until;
use crate::hosts::Hosts;
use crate::place::{HostId, Seat};
use crate::visual::{Drawn, Result};

/// The rows of the space shown, as they read.
pub(super) fn rows(drawn: &Drawn) -> Vec<String> {
    let shell = drawn.shell.clone();
    drawn.cx.read(|cx| {
        let shell = shell.read(cx);
        let shared = shell.shared.read(cx);
        let hosts = Hosts::global(cx);
        let mut rows = Vec::new();
        for at in shared.space_projects(shell.win, cx) {
            let project = &shared.workspace.projects[at];
            rows.push(project.name.to_string());
            for unit in &project.branches {
                let title = unit.title(shared.own_prefix((at, &unit.host), cx)).to_string();
                let main = unit.is_main().then(|| "checkout".to_owned());
                let host = hosts.on_row(&unit.host);
                let link = host.link.map(|said| said.words);
                let host: Vec<&str> = [host.name.as_deref(), link.as_deref()].into_iter().flatten().collect();
                let host = (!host.is_empty()).then(|| host.join(" · "));
                let words: Vec<String> = [Some(title), main, host].into_iter().flatten().collect();
                rows.push(format!("  {}", words.join("  ")));
            }
        }
        rows
    })
}

/// Draws until the rows of `host`'s worktrees say its `link` as it stands, none while it's
/// online, each of the projects whose main checkouts there are `held` listed in the space shown
/// with its worktrees there, and says so with the rows.
pub(super) fn rows_until(
    drawn: &mut Drawn,
    (host, link): (HostId, Option<&str>),
    held: &[&Seat],
    said: &mut Vec<String>,
) -> Result<()> {
    let shell = drawn.shell.clone();
    let shown = |drawn: &mut Drawn| {
        drawn.cx.read(|cx| {
            let shell = shell.read(cx);
            let shared = shell.shared.read(cx);
            let listed = shared.space_projects(shell.win, cx);
            let kept = held.iter().all(|seat| {
                let at = shared.workspace.project_at(seat);
                let units = at.map(|at| &shared.workspace.projects[at].branches);
                at.is_some_and(|at| listed.contains(&at))
                    && units.is_some_and(|units| units.iter().any(|unit| unit.host == host))
            });
            kept && Hosts::global(cx).on_row(&host).link.map(|said| said.words).as_deref() == link
        })
    };
    let words = link.map_or("nothing of its link".into(), |link| format!("\"{link}\""));
    wait_until(drawn, &format!("its worktrees' rows to say {words}"), |drawn| Ok(shown(drawn)))?;
    drawn.draw()?;
    said.push(format!("its {} projects listed, each worktree's row there saying {words}:", held.len()));
    said.extend(rows(drawn));
    Ok(())
}
