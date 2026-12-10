//! Moving a worktree between the two hosts (`docs/hosts.md` 4, 6): one made on this Mac, a
//! terminal, a chat and a chat in its provider's own CLI in it, **Move to** as its menu offers
//! it, the sheet, and the move to the second host and back, the row and the chat's composer while
//! it moves, the chat where it was after, with everything said in it, its tabs following the
//! worktree by its id, and the CLI chat's new CLI resuming its conversation there; a move that
//! waits for a chat at work, cancelled while it waits; a move the second host refuses, its
//! parked copy changed there, with its sentence, **Discard Its Changes** asked first and the move
//! open again after; a worktree made in Cloud on the second host through New Worktree's **On**
//! and **Server**; and the worktree deleted, its sheet saying the copy parked on the second host
//! goes too, and it does.

use std::path::{Path, PathBuf};

use gpui_kit::{AnyWindowHandle, Entity, Modifiers};
use koyo_agent::protocol::ids::ThreadId;
use koyo_agent::protocol::model::ThreadSummary;
use koyo_workspace_control::MoveState;

use super::super::drive::act;
use super::{PATIENCE, answered, host_named, in_focus, last_said, new_worktree_on, shell_on};
use crate::delete_worktree::DeleteWorktreeDialog;
use crate::modal;
use crate::new_worktree::{NewWorktreeDialog, On};
use crate::place::{HostId, Seat, WorktreeId};
use crate::projects::DeleteWorktree;
use crate::shell::moves::{self, CancelMove, Item, MoveSheet};
use crate::visual::{Drawn, Result, prompt};

mod cli;

/// What the worktree that moves is called.
const MOVES: &str = "move-me";
/// What the worktree made on the second host through **On** is called.
const MADE_THERE: &str = "made-on-second";

/// Where a worktree is, as the window has it: its host, its folder there, and how its move
/// stands, while it moves.
type Now = (HostId, PathBuf, Option<MoveState>);

/// The moves, from this Mac's project at `here` to the second host, `second`, and back.
pub(super) fn moves(
    drawn: &mut Drawn,
    (here, second): (&Path, HostId),
    said: &mut Vec<String>,
) -> Result<()> {
    let project = Seat::here(here);
    let made = new_worktree_on(drawn, (&project, MOVES), said)?;
    let id = id_at(drawn, &Seat::here(&made.path))?;
    if !drawn.select(&project, &made.path) {
        return Err(format!("{} isn't listed", made.path.display()));
    }
    shell_on(drawn, HostId::This, "before-the-move", said)?;
    let chat = drawn.chat_sending_on(&Seat::here(&made.path), prompt("Hello before the move"))?;
    answered(drawn, HostId::This, &chat, None)?;
    let (cli, conversation) = cli::opened(drawn, said)?;
    let tabs = tabs(drawn, &id);
    offered(drawn, &id, said)?;

    sheet(drawn, (&id, second), "move-sheet.png", said)?;
    click(drawn, "button-move-confirm")?;
    let there = arrived(drawn, (&id, second), (&chat, Some("moving.png")), said)?;
    same_tabs(drawn, &id, &tabs, said)?;
    said.push(format!("{}", drawn.save("moved.png")?.display()));
    cli::resumed(drawn, (&cli, &conversation), second, said)?;
    sheet(drawn, (&id, HostId::This), "move-back-sheet.png", said)?;
    click(drawn, "button-move-confirm")?;
    arrived(drawn, (&id, HostId::This), (&chat, None), said)?;
    same_tabs(drawn, &id, &tabs, said)?;
    said.push(format!("{}", drawn.save("moved-back.png")?.display()));

    waits_and_is_cancelled(drawn, (&id, second), &chat, said)?;
    refused(drawn, (&id, second), &there.1, said)?;
    made_there(drawn, (&project, second), said)?;
    deleted(drawn, &id, &there.1, said)
}

/// The id of the worktree at `seat`, as the window lists it.
fn id_at(drawn: &Drawn, seat: &Seat) -> Result<WorktreeId> {
    let shell = drawn.shell.clone();
    let id = drawn.cx.read(|cx| {
        let workspace = &shell.read(cx).workspace;
        let (project, branch) = workspace.unit_at(seat)?;
        Some(workspace.projects[project].branches[branch].id.clone())
    });
    id.ok_or_else(|| format!("{} isn't listed", seat.path.display()))
}

/// Where the worktree `id` is now, as the window has it.
fn where_now(drawn: &Drawn, id: &WorktreeId) -> Option<Now> {
    let shell = drawn.shell.clone();
    drawn.cx.read(|cx| {
        let workspace = &shell.read(cx).workspace;
        let (project, branch) = workspace.unit_of(id)?;
        let unit = &workspace.projects[project].branches[branch];
        let state = (unit.moving.as_ref()).map(|moving| moving.state.clone());
        Some((unit.host, unit.worktree.path.clone(), state))
    })
}

/// The kinds of the panes of the worktree `id`'s tabs, in order.
fn tabs(drawn: &Drawn, id: &WorktreeId) -> Vec<String> {
    let shell = drawn.shell.clone();
    drawn.cx.read(|cx| {
        let workspace = &shell.read(cx).workspace;
        let Some((project, branch)) = workspace.unit_of(id) else {
            return Vec::new();
        };
        let unit = &workspace.projects[project].branches[branch];
        let panes = unit.tabs().iter().flat_map(|tab| tab.panes());
        panes.map(|pane| format!("{:?}", pane.kind())).collect()
    })
}

/// Whether the worktree `id` has the tabs `before` had, saying so.
fn same_tabs(drawn: &Drawn, id: &WorktreeId, before: &[String], said: &mut Vec<String>) -> Result<()> {
    let after = tabs(drawn, id);
    if after != before {
        return Err(format!("the worktree's tabs were {before:?}, and are {after:?} after the move"));
    }
    said.push(format!("its tabs followed it by its id: {}", after.join(", ")));
    Ok(())
}

/// What **Move to** offers in the worktree `id`'s menu, which, native, isn't drawn in the window:
/// asked of the worktree's host for each host as it opens.
fn offered(drawn: &mut Drawn, id: &WorktreeId, said: &mut Vec<String>) -> Result<()> {
    let shell = drawn.shell.clone();
    let menu = drawn.cx.update(|cx| {
        shell.update(cx, |shell, cx| {
            shell.ask_moves(id, cx);
            shell.move_to(id, cx).is_some()
        })
    });
    if !menu {
        return Err("the worktree's menu has no Move to".into());
    }
    let offered: Vec<String> = drawn.cx.read(|cx| {
        (moves::destinations(&HostId::This, cx).into_iter())
            .map(|item| match item {
                Item::Entry(entry) => entry.label,
                Item::Cloud(servers) => {
                    let each: Vec<String> = servers.into_iter().map(|entry| entry.label).collect();
                    format!("Cloud: {}", each.join(", "))
                }
            })
            .collect()
    });
    said.push(format!("Move to offers {}, each asked as the menu opens", offered.join(", ")));
    Ok(())
}

/// Opens the sheet of the worktree `id`'s move to `to`, as **Move to** does, and saves it as
/// `picture` once the host has answered: the sheet.
fn sheet(
    drawn: &mut Drawn,
    (id, to): (&WorktreeId, HostId),
    picture: &str,
    said: &mut Vec<String>,
) -> Result<Entity<MoveSheet>> {
    let (shell, window) = (drawn.shell.clone(), drawn.window);
    (drawn.cx)
        .update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| shell.open_move((id.clone(), to), true, window, cx));
        })
        .map_err(|error| error.to_string())?;
    let sheet = answered_sheet(drawn)?;
    let lines = sheet_words(drawn, &sheet);
    said.push(format!("{}", drawn.save_dialog(picture)?.display()));
    said.push(format!("the sheet: {}", lines.join(" ")));
    Ok(sheet)
}

/// The words of what the move's sheet `sheet` says under its title.
fn sheet_words(drawn: &mut Drawn, sheet: &Entity<MoveSheet>) -> Vec<String> {
    drawn.cx.read(|cx| sheet.read(cx).lines(cx).into_iter().map(|line| line.words).collect())
}

/// The move's sheet open now, once it says what the host answered.
fn answered_sheet(drawn: &mut Drawn) -> Result<Entity<MoveSheet>> {
    let mut open = None;
    (drawn.until(PATIENCE, |drawn| {
        open = drawn.cx.read(modal::current::<MoveSheet>);
        let lines = open.as_ref().map(|sheet| drawn.cx.read(|cx| sheet.read(cx).lines(cx)));
        Ok(lines.is_some_and(|lines| lines.iter().all(|line| line.mark.is_none())))
    }))
    .map_err(|error| format!("the move's sheet didn't say what the host answered: {error}"))?;
    open.ok_or_else(|| "no sheet is open".into())
}

/// Clicks what the dialog open now noted as `name`, once it's drawn.
fn click(drawn: &mut Drawn, name: &str) -> Result<()> {
    let window: AnyWindowHandle = (drawn.cx.read(modal::window)).ok_or("no dialog is open")?;
    (drawn.cx)
        .update_window(window, |_, window, cx| window.draw(cx).clear(cx))
        .map_err(|error| error.to_string())?;
    let at = crate::visual::noted(name).ok_or_else(|| format!("{name} wasn't drawn"))?.center();
    drawn.cx.simulate_click(window, at, Modifiers::default());
    drawn.draw()
}

/// Draws until the worktree `id` is on `to`, its move over, saving the window while it moves as
/// `moving`, if asked to and it's seen: where it is there. The chat `chat` shown, with what it
/// said there.
fn arrived(
    drawn: &mut Drawn,
    (id, to): (&WorktreeId, HostId),
    (chat, moving): (&ThreadId, Option<&str>),
    said: &mut Vec<String>,
) -> Result<Now> {
    let mut seen: Vec<String> = Vec::new();
    let mut pictured = None;
    (drawn.until(PATIENCE, |drawn| {
        let Some(now) = where_now(drawn, id) else {
            return Ok(false);
        };
        let stands = now.2.as_ref().map(|state| format!("{state:?}"));
        if let Some(stands) = stands.filter(|stands| seen.last() != Some(stands)) {
            seen.push(stands);
        }
        if let (Some(MoveState::Moving { .. }), Some(name), None) = (&now.2, moving, &pictured) {
            in_focus(drawn)?;
            let still = where_now(drawn, id)
                .is_some_and(|now| matches!(now.2, Some(MoveState::Moving { .. })));
            pictured = if still { Some(drawn.save(name)?) } else { None };
        }
        Ok(now.0 == to && now.2.is_none())
    }))
    .map_err(|error| format!("the worktree didn't arrive on {to:?}, its move {seen:?}: {error}"))?;
    if let Some(picture) = pictured {
        said.push(format!("{}", picture.display()));
    }
    let name = drawn.cx.read(|cx| host_named(to, cx));
    said.push(format!("the worktree moved to {name}, its move {}", seen.join(", then ")));
    if !drawn.show_pane(|pane| pane.chat() == Some(chat)) {
        return Err("the chat's tab didn't follow the worktree".into());
    }
    let had = last_said(drawn, to, chat).ok_or_else(|| format!("{name} doesn't have the chat"))?;
    in_focus(drawn)?;
    said.push(format!("the chat is where it was, reached on {name}, having said {had}"));
    where_now(drawn, id).ok_or_else(|| "the worktree isn't listed".into())
}

/// Whether this Mac's chat `chat` is at work, as its host says.
fn at_work(drawn: &Drawn, chat: &ThreadId) -> bool {
    let shell = drawn.shell.clone();
    drawn.cx.read(|cx| {
        let chats = shell.read(cx).chat_tabs.of(&HostId::This).map(|chats| chats.read(cx));
        chats.and_then(|chats| chats.summary(chat)).is_some_and(ThreadSummary::at_work)
    })
}

/// A move of the worktree `id` to `to` started while its chat `chat` is at work: it waits for
/// the chat, the sheet and the row saying so, and is cancelled while it waits.
fn waits_and_is_cancelled(
    drawn: &mut Drawn,
    (id, to): (&WorktreeId, HostId),
    chat: &ThreadId,
    said: &mut Vec<String>,
) -> Result<()> {
    let before = last_said(drawn, HostId::This, chat);
    drawn.send_on(&HostId::This, chat, prompt("Stream 5 tokens a second for 20 seconds"))?;
    (drawn.until(PATIENCE, |drawn| Ok(at_work(drawn, chat))))
        .map_err(|error| format!("the chat didn't go to work: {error}"))?;
    let sheet = sheet(drawn, (id, to), "move-waits-sheet.png", said)?;
    let lines = sheet_words(drawn, &sheet);
    if !lines.iter().any(|line| line == "It moves when its chat finishes.") {
        return Err(format!("the sheet of a move whose chat is at work said {lines:?}"));
    }
    click(drawn, "button-move-confirm")?;
    (drawn.until(PATIENCE, |drawn| {
        Ok(matches!(where_now(drawn, id), Some((_, _, Some(MoveState::Waiting { .. })))))
    }))
    .map_err(|error| format!("the move didn't wait for the chat: {error}"))?;
    in_focus(drawn)?;
    said.push(format!("{}", drawn.save("move-waiting.png")?.display()));
    act(drawn, Box::new(CancelMove(id.clone())))?;
    (drawn.until(PATIENCE, |drawn| {
        Ok(matches!(where_now(drawn, id), Some((HostId::This, _, None))))
    }))
    .map_err(|error| format!("the move wasn't cancelled: {error}"))?;
    in_focus(drawn)?;
    said.push(format!("{}", drawn.save("move-cancelled.png")?.display()));
    said.push("the move waited for the chat at work, and Cancel cancelled it".into());
    answered(drawn, HostId::This, chat, before.as_deref())
}

/// A move of the worktree `id` to `to` refused, its copy parked there at `parked` changed after
/// the work left it: the sheet says why, **Discard Its Changes** asks first, and once they're
/// discarded the sheet offers the move again.
fn refused(
    drawn: &mut Drawn,
    (id, to): (&WorktreeId, HostId),
    parked: &Path,
    said: &mut Vec<String>,
) -> Result<()> {
    std::fs::write(parked.join("README.md"), "Changed on the second host.\n")
        .map_err(|error| format!("the parked copy couldn't be changed: {error}"))?;
    let sheet = sheet(drawn, (id, to), "move-refused.png", said)?;
    let lines = sheet_words(drawn, &sheet);
    if !lines.iter().any(|line| line.ends_with("changed after the work left it.")) {
        return Err(format!("the sheet of a move to a changed parked copy said {lines:?}"));
    }
    click(drawn, "button-move-discard")?;
    let mut asked = None;
    (drawn.until(PATIENCE, |drawn| {
        asked = drawn.cx.read(modal::asked);
        Ok(asked.is_some())
    }))
    .map_err(|error| format!("Discard Its Changes asked nothing: {error}"))?;
    said.push(format!("{}", drawn.save_dialog("discard-question.png")?.display()));
    said.push(format!("Discard Its Changes asks: {}", asked.unwrap_or_default().join(" / ")));
    click(drawn, "button-confirm-yes")?;
    let sheet = answered_sheet(drawn)?;
    let lines = sheet_words(drawn, &sheet);
    if lines.iter().any(|line| line.ends_with("changed after the work left it.")) {
        return Err(format!("after discarding, the sheet still said {lines:?}"));
    }
    said.push(format!("{}", drawn.save_dialog("discarded.png")?.display()));
    said.push(format!("discarded, the move is open again: {}", lines.join(" ")));
    click(drawn, "button-move-cancel")
}

/// New Worktree on this Mac's project `project`, `second` a Mac and the pool's only other host:
/// Cloud is dimmed, saying where to add a server, as a Mac is none (`docs/cloud.md` 6.2), and
/// choosing it leaves the worktree on this Mac. Cancelled, with nothing made.
fn no_server(
    drawn: &mut Drawn,
    (project, second): (&Seat, HostId),
    said: &mut Vec<String>,
) -> Result<()> {
    let (shell, window) = (drawn.shell.clone(), drawn.window);
    let key = drawn.cx.read(|cx| {
        let workspace = &shell.read(cx).workspace;
        workspace.project_at(project).map(|at| workspace.projects[at].key.clone())
    });
    let key = key.ok_or("this Mac's project isn't listed")?;
    let weak = shell.downgrade();
    (drawn.cx)
        .update_window(window, |_, window, cx| {
            crate::new_worktree::open_named(weak, (key, project.clone()), MADE_THERE, window, cx);
        })
        .map_err(|error| error.to_string())?;
    let mut open = None;
    (drawn.until(PATIENCE, |drawn| {
        open = drawn.cx.read(modal::current::<NewWorktreeDialog>);
        Ok(open.as_ref().is_some_and(|dialog| drawn.cx.read(|cx| dialog.read(cx).branches_read())))
    }))
    .map_err(|error| format!("New Worktree didn't read the branches: {error}"))?;
    let dialog = open.ok_or("New Worktree isn't open")?;
    drawn.cx.update(|cx| {
        dialog.update(cx, |dialog, cx| {
            dialog.choose(On::Cloud, cx);
            dialog.pick_server(second, cx);
        });
    });
    said.push(format!("{}", drawn.save_dialog("new-worktree-on.png")?.display()));
    click(drawn, "button-new-worktree-create")?;
    let made = |drawn: &Drawn| {
        let shell = drawn.shell.clone();
        drawn.cx.read(|cx| {
            (shell.read(cx).workspace.projects.iter())
                .flat_map(|project| &project.branches)
                .any(|unit| unit.host == second && unit.worktree.path.ends_with(MADE_THERE))
        })
    };
    (drawn.until(PATIENCE, |drawn| Ok(made(drawn))))
        .map_err(|error| format!("New Worktree made nothing on the second host: {error}"))?;
    let name = drawn.cx.read(|cx| host_named(second, cx));
    in_focus(drawn)?;
    said.push(format!("{}", drawn.save("made-on-second.png")?.display()));
    said.push(format!("New Worktree, On {name}, made {MADE_THERE} there"));
    Ok(())
}

/// The worktree `id` deleted: the sheet says its copy parked at `parked` on the second host goes
/// too, and it does.
fn deleted(drawn: &mut Drawn, id: &WorktreeId, parked: &Path, said: &mut Vec<String>) -> Result<()> {
    act(drawn, Box::new(DeleteWorktree(id.clone())))?;
    let mut open = None;
    let mut copies = Vec::new();
    (drawn.until(PATIENCE, |drawn| {
        open = drawn.cx.read(modal::current::<DeleteWorktreeDialog>);
        copies = (open.as_ref())
            .map(|dialog| drawn.cx.read(|cx| dialog.read(cx).named_copies().to_vec()))
            .unwrap_or_default();
        Ok(!copies.is_empty())
    }))
    .map_err(|error| format!("the delete sheet said nothing of the parked copy: {error}"))?;
    let dialog = open.ok_or("the delete sheet isn't open")?;
    said.push(format!("{}", drawn.save_dialog("delete-with-copy.png")?.display()));
    said.push(format!("the delete sheet: {}", copies.join(" ")));
    let window = (drawn.cx.read(modal::window)).ok_or("the delete sheet has no window")?;
    (drawn.cx)
        .update_window(window, |_, window, cx| {
            dialog.update(cx, |dialog, cx| dialog.confirm(window, cx));
        })
        .map_err(|error| error.to_string())?;
    (drawn.until(PATIENCE, |drawn| Ok(where_now(drawn, id).is_none() && !parked.exists())))
        .map_err(|error| format!("the worktree or its parked copy stayed: {error}"))?;
    in_focus(drawn)?;
    said.push(format!("{}", drawn.save("deleted.png")?.display()));
    said.push("deleted, and its copy parked on the second host went too".into());
    Ok(())
}
