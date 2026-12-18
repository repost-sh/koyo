//! Chats on the other host (RA-G), for the lane check (`visual::lane`): one opened in its project
//! and said to, a picture sent with a message, one closed from another device, sending while the
//! host's away and once it's back, the banner for a provider the host says isn't installed, and a
//! draft with a picture kept here across runs.

use std::path::PathBuf;

use gpui_kit::{Entity, Focusable as _};
use koyo_agent::model::{Item, ItemBody};

use crate::chat::Connection;
use crate::chat::view::ChatView;
use crate::model::PaneKind;
use crate::place::Seat;
use crate::shell::NewChat;
use crate::visual::lane::{Lane, Ran, Step};
use crate::visual::{Drawn, Result};

/// How big a side of RA-G-03's picture is, in pixels: four bytes each, 9 MiB in all.
const SIDE: u32 = 1536;

/// The step `id` takes, if it's one of the chats'.
pub fn steps(id: &str) -> Option<fn(&mut Lane, &Step) -> Ran> {
    Some(match id {
        "RA-G-01" => said_to,
        "RA-G-03" => attached,
        "RA-G-04" => closed_elsewhere,
        "RA-G-06" => while_away,
        "RA-G-07" => not_installed,
        "RA-G-08" => draft,
        "RA-G-08-back" => draft_back,
        _ => return None,
    })
}

/// The view of the chat tab shown, if a chat's shown.
fn shown_chat(drawn: &Drawn) -> Option<Entity<ChatView>> {
    let shell = drawn.shell.clone();
    drawn.cx.read(|cx| {
        let (by, shared) = (shell.read(cx).win, shell.read(cx).shared.read(cx));
        let tab = shared.workspace.tab_shown(by)?;
        let pane = (tab.panes().into_iter()).find(|pane| pane.kind() == PaneKind::Chat)?;
        shared.chat_tabs.view(pane.id).cloned()
    })
}

/// The chat panes of the checkout `at`, by their ids.
fn chats_in(drawn: &Drawn, at: &Seat) -> Vec<u64> {
    drawn.panes_in(at, |pane| (pane.kind() == PaneKind::Chat).then_some(pane.id))
}

/// Shows the chat of pane `id`, as a click on its tab does: its view.
fn show_chat(lane: &mut Lane, id: u64) -> Result<Entity<ChatView>> {
    if !lane.drawn.show_pane(|pane| pane.id == id) {
        return Err(format!("chat pane {id} has no tab"));
    }
    lane.until("the chat shown", |drawn| Ok(shown_chat(drawn).is_some()))?;
    shown_chat(&lane.drawn).ok_or_else(|| "no chat is shown".into())
}

/// A new chat in the checkout selected, as File → New Chat opens it: its view.
fn new_chat(lane: &mut Lane) -> Result<Entity<ChatView>> {
    let window = lane.drawn.window;
    lane.drawn.cx.dispatch_action(window, NewChat);
    lane.drawn.draw()?;
    lane.until("the new chat shown", |drawn| Ok(shown_chat(drawn).is_some()))?;
    shown_chat(&lane.drawn).ok_or_else(|| "no chat is shown".into())
}

/// The other host's project, its main checkout selected, and a chat of it shown: the one shown
/// if it's there, else its first, else a new one.
fn chat_of_project(lane: &mut Lane) -> Result<(Seat, Entity<ChatView>)> {
    let (_, project) = lane.on_project()?;
    let theirs = chats_in(&lane.drawn, &project);
    let shown = shown_chat(&lane.drawn);
    let view = match (theirs.first(), shown) {
        (Some(_), Some(view)) => view,
        (Some(&id), None) => show_chat(lane, id)?,
        (None, _) => new_chat(lane)?,
    };
    Ok((project, view))
}

/// Gives `view`'s composer the keyboard, as a click in it does, and types `text` there.
fn type_in_composer(lane: &mut Lane, view: &Entity<ChatView>, text: &str) -> Result<()> {
    let window = lane.drawn.window;
    let composer = lane.drawn.cx.read(|cx| view.read(cx).composer.clone());
    (lane.drawn.cx.update_window(window, |_, window, cx| {
        let focus = composer.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }))
    .map_err(|error| error.to_string())?;
    lane.type_in(window, text)?;
    lane.saw(format!("typed: {text}"));
    Ok(())
}

/// Says `text` in `view`'s chat: typed in its composer, and Enter.
fn say(lane: &mut Lane, view: &Entity<ChatView>, text: &str) -> Result<()> {
    type_in_composer(lane, view, text)?;
    let window = lane.drawn.window;
    lane.press_in(window, "enter")
}

/// `view`'s chat's rows, a line each, as its timeline shows them: none before it has a chat.
fn rows(drawn: &mut Drawn, view: &Entity<ChatView>) -> Vec<String> {
    drawn.cx.update(|cx| {
        let (chats, composer) = {
            let view = view.read(cx);
            (view.chats.clone(), view.composer.clone())
        };
        let Some(id) = composer.read(cx).chat(cx) else {
            return Vec::new();
        };
        let thread = chats.update(cx, |chats, cx| chats.thread(&id, cx));
        let thread = thread.read(cx);
        let items = thread.replica().map_or(&[][..], |replica| replica.items.as_slice());
        items.iter().filter_map(row).collect()
    })
}

/// A row of a chat as text: who said it, and what.
fn row(item: &Item) -> Option<String> {
    Some(match &item.body {
        ItemBody::UserMessage(message) if message.attachments.is_empty() => {
            format!("you: {}", message.text)
        }
        ItemBody::UserMessage(message) => {
            let names: Vec<&str> = (message.attachments.iter()).map(|file| file.name.as_str()).collect();
            format!("you: {}  [attached: {}]", message.text, names.join(", "))
        }
        ItemBody::AssistantText(text) => format!("agent: {}", text.text),
        ItemBody::Notice(notice) => format!("notice: {}", notice.text),
        _ => return None,
    })
}

/// Draws until a row of `view`'s chat holds `wanted` after `says`: the rows then.
fn rows_until(lane: &mut Lane, view: &Entity<ChatView>, says: &str, wanted: &str) -> Result<Vec<String>> {
    let what = format!("a row saying {says}{wanted}");
    lane.until(&what, |drawn| {
        Ok(rows(drawn, view).iter().any(|row| row.starts_with(says) && row.contains(wanted)))
    })?;
    Ok(rows(&mut lane.drawn, view))
}

/// The words over `view`'s composer, and what's typed and attached in it.
fn composer_words(lane: &Lane, view: &Entity<ChatView>) -> (Vec<String>, String, Vec<String>) {
    lane.drawn.cx.read(|cx| {
        let composer = view.read(cx).composer.read(cx);
        (composer.said(), composer.typed(cx), composer.attached())
    })
}

/// RA-G-01: a new chat in the other host's project, said to: the provider's answer names what was
/// said, and the chat's tab is under the host.
pub fn said_to(lane: &mut Lane, step: &Step) -> Ran {
    let (_, project) = lane.on_project()?;
    let view = new_chat(lane)?;
    let message = format!("{} hello", step.marker());
    say(lane, &view, &message)?;
    let rows = rows_until(lane, &view, "agent: ", &message)?;
    lane.saw_all("rows", &rows);
    let under = chats_in(&lane.drawn, &project).len();
    lane.expect(under > 0, "the chat's tab under the host's project")?;
    Ok(format!("the answer named \"{message}\"; the tab is under {}", lane.plan.host))
}

/// A picture of noise `SIDE` pixels square, 9 MiB as PNG, made under the run's folder: its path.
fn noise_picture(lane: &Lane, name: &str) -> Result<PathBuf> {
    let path = lane.file(&format!("{name}.png"));
    let mut state: u32 = 0x9e37_79b9;
    let picture = image::RgbaImage::from_fn(SIDE, SIDE, |_, _| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        image::Rgba(state.to_le_bytes())
    });
    picture.save(&path).map_err(|error| error.to_string())?;
    Ok(path)
}

/// Attaches the file at `path` to `view`'s composer, as dropping it there does, and waits until
/// it's taken in.
fn attach(lane: &mut Lane, view: &Entity<ChatView>, path: PathBuf) -> Result<()> {
    let composer = lane.drawn.cx.read(|cx| view.read(cx).composer.clone());
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    lane.drawn.cx.update(|cx| composer.update(cx, |composer, cx| composer.attach_paths(&[path], cx)));
    lane.saw(format!("dropped {name} on the composer"));
    lane.until("the picture taken in", |drawn| {
        Ok(drawn.cx.read(|cx| {
            let composer = composer.read(cx);
            !composer.still_attaching() && !composer.attached().is_empty()
        }))
    })?;
    let (said, _, attached) = composer_words(lane, view);
    lane.saw_all("over the composer", &said);
    lane.saw_all("attached", &attached);
    Ok(())
}

/// RA-G-03: a message with a 9 MiB picture: it shows the picture's tile.
pub fn attached(lane: &mut Lane, step: &Step) -> Ran {
    let (_, view) = chat_of_project(lane)?;
    let marker = step.marker();
    let picture = noise_picture(lane, &marker)?;
    let size = std::fs::metadata(&picture).map_err(|error| error.to_string())?.len();
    lane.saw(format!("made {} ({size} bytes)", picture.display()));
    attach(lane, &view, picture.clone())?;
    let message = format!("{marker} picture");
    say(lane, &view, &message)?;
    let name = picture.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let rows = rows_until(lane, &view, &format!("you: {message}  [attached: "), &name)?;
    lane.saw_all("rows", &rows);
    Ok(format!("the message shows {name}, {size} bytes, attached"))
}

/// RA-G-06: the chat readable while the other host's away, sending saying it can't reach it,
/// and sending working once it's back.
pub fn while_away(lane: &mut Lane, step: &Step) -> Ran {
    let (_, view) = chat_of_project(lane)?;
    let name = lane.plan.host.clone();
    lane.outside("RA-G-06-down", &format!("Take {name}'s Tailscale down, then write control/RA-G-06-down.go"))?;
    let kept = rows(&mut lane.drawn, &view);
    lane.saw_all("rows while away", &kept);
    lane.expect(!kept.is_empty(), "the chat still readable")?;
    let marker = step.marker();
    say(lane, &view, &format!("{marker} while away"))?;
    lane.until("the composer to say why it didn't go", |drawn| {
        Ok(drawn.cx.read(|cx| !view.read(cx).composer.read(cx).said().is_empty()))
    })?;
    lane.picture("-away")?;
    let (said, typed, _) = composer_words(lane, &view);
    lane.saw_all("over the composer", &said);
    lane.saw(format!("in the composer: {typed}"));
    lane.outside("RA-G-06-up", &format!("Bring {name}'s Tailscale back up, then write control/RA-G-06-up.go"))?;
    let chats = lane.drawn.cx.read(|cx| view.read(cx).chats.clone());
    lane.until("the chats reached again", |drawn| {
        Ok(drawn.cx.read(|cx| *chats.read(cx).connection() == Connection::Connected))
    })?;
    let message = format!("{marker} while away");
    lane.expect(typed == message, format!("\"{message}\" given back to the composer"))?;
    lane.saw("pressed: Enter, sending again what came back");
    let window = lane.drawn.window;
    lane.press_in(window, "enter")?;
    let rows = rows_until(lane, &view, "agent: ", &message)?;
    lane.saw_all("rows once back", &rows);
    Ok(format!("away it said \"{}\"; back, it went and was answered", said.join(" ")))
}

/// RA-G-07: a new chat with a provider the other host says isn't installed: the banner says to
/// run the host's own command in a terminal on it. With none missing there's nothing to show.
pub fn not_installed(lane: &mut Lane, _: &Step) -> Ran {
    lane.on_project()?;
    let view = new_chat(lane)?;
    let chats = lane.drawn.cx.read(|cx| view.read(cx).chats.clone());
    lane.until("the host to say its providers", |drawn| {
        Ok(drawn.cx.read(|cx| !chats.read(cx).providers().read(cx).is_empty()))
    })?;
    let statuses: Vec<(String, String)> = lane.drawn.cx.read(|cx| {
        (chats.read(cx).providers().read(cx).iter())
            .map(|status| (status.provider.clone(), format!("{:?}", status.state)))
            .collect()
    });
    let listed: Vec<String> = statuses.iter().map(|(provider, state)| format!("{provider}: {state}")).collect();
    lane.saw_all("the host's providers", &listed);
    let Some((missing, _)) = statuses.iter().find(|(_, state)| state == "Missing") else {
        return Ok(format!("{} says no provider is missing: {}", lane.plan.host, listed.join(", ")));
    };
    let composer = lane.drawn.cx.read(|cx| view.read(cx).composer.clone());
    let window = lane.drawn.window;
    (lane.drawn.cx.update_window(window, |_, window, cx| {
        composer.update(cx, |composer, cx| composer.choose_provider(missing, window, cx));
    }))
    .map_err(|error| error.to_string())?;
    lane.drawn.draw()?;
    let (said, _, _) = composer_words(lane, &view);
    lane.saw_all("over the composer", &said);
    let wanted = format!("Run this in a terminal on {}:", lane.plan.host);
    lane.expect_words(&said, &wanted)?;
    Ok(format!("{missing}: \"{}\"", said.join(" / ")))
}

/// RA-G-08: a draft with a picture typed in the other host's chat and left unsent, for the next
/// run, after the app was quit, to find again.
pub fn draft(lane: &mut Lane, step: &Step) -> Ran {
    let (_, view) = chat_of_project(lane)?;
    let marker = step.marker();
    let picture = noise_picture(lane, &marker)?;
    attach(lane, &view, picture)?;
    type_in_composer(lane, &view, &format!("{marker} draft"))?;
    let (_, typed, attached) = composer_words(lane, &view);
    lane.saw(format!("in the composer: {typed}"));
    lane.saw_all("attached", &attached);
    Ok(format!("\"{typed}\" and {} left unsent", attached.join(", ")))
}

/// RA-G-08, in a run after the app was quit: the draft and its picture back in the chat's
/// composer.
pub fn draft_back(lane: &mut Lane, step: &Step) -> Ran {
    let (_, project) = lane.on_project()?;
    let marker = step.marker();
    let wanted = format!("{marker} draft");
    lane.until("the project's chats back", |drawn| Ok(!chats_in(drawn, &project).is_empty()))?;
    for id in chats_in(&lane.drawn, &project) {
        let view = show_chat(lane, id)?;
        let (_, typed, attached) = composer_words(lane, &view);
        if typed.contains(&wanted) {
            lane.saw(format!("in the composer: {typed}"));
            lane.saw_all("attached", &attached);
            lane.expect(attached.iter().any(|name| name.contains(&marker)), "its picture attached")?;
            return Ok(format!("\"{typed}\" and {} back", attached.join(", ")));
        }
    }
    Err(format!("no chat of the project has \"{wanted}\" in its composer"))
}

/// RA-G-04: a new chat in the other host's project, said to, closed from another device: its tab
/// closes in the window by itself.
pub fn closed_elsewhere(lane: &mut Lane, step: &Step) -> Ran {
    let (member, project) = lane.on_project()?;
    let view = new_chat(lane)?;
    let message = format!("{} to close", step.marker());
    say(lane, &view, &message)?;
    let rows = rows_until(lane, &view, "agent: ", &message)?;
    lane.saw_all("rows", &rows);
    let id = lane.drawn.cx.read(|cx| view.read(cx).composer.read(cx).chat(cx)).ok_or("the chat has no thread")?;
    let shell = lane.drawn.shell.clone();
    let pane = |drawn: &Drawn| {
        drawn.cx.read(|cx| shell.read(cx).shared.read(cx).workspace.find_chat_pane(member, &id))
    };
    let (_, shown) = pane(&lane.drawn).ok_or("the chat has no tab")?;
    let title = lane.pane_title(|found| found.id == shown);
    let name = lane.plan.host.clone();
    let asked = format!(
        "Close the chat \"{title}\" (chat {}) on {name} from another device, then write \
         control/RA-G-04.go",
        id.0
    );
    let said = lane.outside("RA-G-04", &asked)?;
    lane.saw(format!("outside said: {said}"));
    lane.until("its tab to close by itself", |drawn| Ok(pane(drawn).is_none()))?;
    lane.drawn.draw()?;
    lane.expect(!chats_in(&lane.drawn, &project).contains(&shown), "its tab gone from the checkout")?;
    Ok(format!("the tab of chat {}, \"{title}\", closed by itself; outside: {said}", id.0))
}
