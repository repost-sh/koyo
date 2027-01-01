//! A chat's details (`docs/chat.md` 5.3): where it works and how that's going. Its branch and
//! folder, what's changed there, its subagents, how full its conversation is and how far the plan
//! of its task has come. They're a card in the window's right sidebar (`shell/chat_details.rs`),
//! beside the panes of the tab the chat is in, which shows the card of the chat a person is in;
//! closed, the chat's controls in its pane's header still say how far the plan has come.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyView, App, ClickEvent, Context, Entity, InteractiveElement as _, IntoElement,
    KeyBinding, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, actions, div, px,
};
use koyo_agent::replica::Replica;
use koyo_agent::words::{NEARLY_FULL, context_line, context_percent};
use koyo_workspace_control::words::checkout as words;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

mod artifacts;
mod card;
mod commit_dialog;
mod controls;
mod git_actions;
mod list;
mod orchestrator;
mod progress;
mod scripts;
mod subagents;
mod swarm;

#[cfg(test)]
pub(in crate::chat) use git_actions::{commit_files, went_old};
pub(super) use git_actions::window_active_again;
pub(in crate::chat) use card::Card;
pub(in crate::chat) use controls::Controls;

use list::{
    GAP, Line, PAD, Section, THING, WORDS, aside, clickable, fact, fact_beside, footnote, subheadline, thing,
};

use super::{ChatView, ChatViewEvent};
use crate::checkout::Checkout;
use crate::editor::ShowChangesInTab;
use crate::menu::MenuItem;
use crate::place::Key;
use crate::settings::{self, ChatDetails, DetailsItem, FlipDetailsItem};
use crate::shell::file_name;
use crate::symbol::symbol;
use crate::theme::{self, Palette, on_mac};

actions!(chat, [ToggleDetails]);


pub(in super::super) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("cmd-shift-b", ToggleDetails, None)]);
}

/// Where a chat works, as the shell knows it.
#[derive(Clone, PartialEq)]
pub(in super::super) struct Workplace {
    pub(in super::super) branch: SharedString,
    pub(in super::super) folder: PathBuf,
    /// The project it.s in, by its key.
    pub(in super::super) project: Key,
    pub(in super::super) is_main: bool,
    pub(in super::super) checkout: Entity<Checkout>,
}

#[derive(Default)]
pub(super) struct Details {
    place: Option<Workplace>,
    /// Whether the subagents that ended show.
    previous: bool,
    /// What a person opened or closed of the plan, by its steps' ids, phases' and sub-steps'
    /// alike: it holds over what a step's status opens.
    opened_steps: HashMap<String, bool>,
    git: git_actions::GitState,
}

impl Details {
    /// Follows where the chat works, which is new when it's on another branch.
    pub(super) fn set_place(&mut self, place: Workplace, cx: &mut Context<ChatView>) -> bool {
        let new = self.place.as_ref() != Some(&place);
        if new {
            self.git.moved(&place.checkout, cx);
            self.place = Some(place);
        }
        new
    }

    #[cfg(test)]
    pub(super) fn folder(&self) -> Option<PathBuf> {
        self.place.as_ref().map(|place| place.folder.clone())
    }
}

/// Whether the sidebar is open on the chats' cards.
pub(in super::super) fn open(cx: &App) -> bool {
    settings::get(cx).chat_details.open
}

/// What the card's controls in the pane's header keep up with as the chat's drawn, told once it
/// is: what they show.
pub(super) fn follow(window: &mut Window, cx: &mut Context<ChatView>) {
    cx.defer_in(window, |view, _, cx| controls::tell(view, cx));
}

/// Opens the sidebar on the chats' cards, or closes it.
pub(in crate::chat) fn toggle(cx: &mut App) {
    settings::update(cx, |settings| settings.chat_details.open ^= true);
}

impl ChatView {
    /// What the chat adds to its pane's header: the card's controls.
    pub fn header(&self) -> AnyView {
        self.header.clone().into()
    }

    /// The chat's card, which the window's right sidebar shows.
    pub fn card(&self) -> AnyView {
        self.card.clone().into()
    }

    /// Forks the currently shown chat into a new branched conversation tab.
    pub(super) fn fork_chat(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.showing().map(|shown| shown.id.clone()) else {
            return;
        };
        let forking = self.chats.update(cx, |chats, cx| chats.fork(&id, cx));
        cx.spawn(async move |view, cx| {
            match forking.await {
                Ok(thread) => {
                    view.update(cx, |_, cx| {
                        cx.emit(ChatViewEvent::Forked {
                            id: thread.id,
                            cwd: PathBuf::from(thread.cwd),
                            provider: thread.provider,
                        });
                    })
                    .ok();
                }
                Err(error) => log::warn!("forking chat failed: {error}"),
            }
        })
        .detach();
    }
}

/// The card's parts, one under another, as tall as what they show: the phone's page of a tab's
/// info (`koyo-swift/KoyoKit/Sources/KoyoKit/Info/InfoPage.swift`), in its order and its design,
/// with what only the Mac does in lines of its own.
fn card(view: &ChatView, cx: &Context<ChatView>) -> AnyElement {
    let p = theme::palette(cx);
    let choice = &settings::get(cx).chat_details;
    let replica = view
        .showing()
        .and_then(|shown| shown.thread.read(cx).replica());
    let on = |item, section: Option<Section>| section.filter(|_| choice.shows(item));
    let sections = [
        worktree(view, choice, p, cx),
        on(DetailsItem::Scripts, scripts::section(view, p, cx)),
        orchestrator::section(replica, p, cx),
        swarm::section(replica, p, cx),
        artifacts::section(replica, p, cx),
        on(DetailsItem::Subagents, subagents::section(view, replica, p, cx)),
        on(DetailsItem::Context, context(replica, p)),
        progress::section(view, replica, p, cx),
        session(view, replica, p, cx),
    ];
    list::list(sections.into_iter().flatten(), p)
        .debug_selector(|| "chat-details-card".into())
        .into_any_element()
}

/// Where the chat works: its branch and folder, how the branch stands, and what's changed there.
fn worktree(
    view: &ChatView,
    choice: &ChatDetails,
    p: Palette,
    cx: &Context<ChatView>,
) -> Option<Section> {
    let place = view.details.place.as_ref()?;
    let git = choice.shows(DetailsItem::Git);
    let mut lines = Vec::new();
    if choice.shows(DetailsItem::Worktree) {
        lines.push(Line::new(fact("arrow.triangle.branch", place.branch.clone(), p), WORDS));
        lines.push(folder(place, p, cx));
    }
    if git {
        lines.extend(git_actions::branch(view, p, cx));
    }
    if choice.shows(DetailsItem::Changes) {
        lines.push(changes(place, p, cx));
    }
    if git {
        lines.extend(git_actions::work(view, p, cx));
    }
    Some(Section::new(lines))
}

fn folder(place: &Workplace, p: Palette, cx: &Context<ChatView>) -> Line {
    let folder = place.folder.clone();
    let called = if place.is_main {
        "Main checkout".to_owned()
    } else {
        file_name(&folder)
    };
    let line = clickable(fact("folder", called, p), "chat-details-folder", p)
        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.reveal_path(&folder)));
    Line::new(line, WORDS)
}

fn changes(place: &Workplace, p: Palette, cx: &Context<ChatView>) -> Line {
    let checkout = place.checkout.read(cx);
    let (added, removed) = checkout.totals();
    let lines = subheadline(div())
        .flex()
        .flex_shrink_0()
        .gap(px(on_mac(8.)))
        .when(added > 0, |lines| lines.child(aside(format!("+{added}"), p.added)))
        .when(removed > 0, |lines| lines.child(aside(format!("−{removed}"), p.removed)));
    let says = words::changes(checkout.files().len());
    let line = fact_beside("plus.forwardslash.minus", says, lines, p);
    let line = clickable(line, "chat-details-changes", p)
        .debug_selector(|| "chat-details-changes".into())
        .on_click(|_, window, cx| window.dispatch_action(Box::new(ShowChangesInTab), cx));
    Line::new(line, WORDS)
}

/// The session itself: the agent it's on, the folders it has besides its own, and what forks it.
fn session(
    view: &ChatView,
    replica: Option<&Replica>,
    p: Palette,
    cx: &Context<ChatView>,
) -> Option<Section> {
    let thread = &replica?.thread;
    let providers = view.chats.read(cx).providers().read(cx);
    let can_fork = thread.session_id.is_some()
        && crate::chat::catalog::capabilities_in(providers, &thread.provider).fork;
    let said = |mark, says: String, what| {
        Line::new(fact_beside(mark, says, footnote(aside(what, p.muted)), p), WORDS)
    };
    let agent = thread.agent.clone().filter(|name| !name.is_empty());
    let mut lines: Vec<Line> =
        agent.map(|agent| said("person.crop.circle", agent, "Agent")).into_iter().collect();
    let folders = thread.additional_directories.iter();
    lines.extend(folders.map(|dir| said("folder.badge.plus", file_name(Path::new(dir)), "Extra")));
    if can_fork {
        let mark = symbol("arrow.triangle.branch", THING).text_color(p.accent);
        let fork = clickable(thing(mark, "Fork Chat", None), "chat-details-fork", p)
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.fork_chat(cx)));
        lines.push(Line::new(fork, WORDS));
    }
    Some(Section::new(lines).titled(list::title("Session")))
}

/// How full the conversation is, red once it's about to want compacting.
fn context(replica: Option<&Replica>, p: Palette) -> Option<Section> {
    let (held, room) = replica?.context()?;
    let percent = context_percent(held, room);
    let fill = if percent >= NEARLY_FULL { p.danger } else { p.muted };
    let share = f32::from(percent) / 100.;
    let gauge = list::gauge(div().child("Context"), context_line(held, room), GAP, (share, fill), p);
    Some(Section::new(vec![Line::new(gauge, PAD)]))
}

/// What a person can turn on and off of the card.
fn items(choice: &ChatDetails) -> Vec<MenuItem> {
    DetailsItem::ALL
        .into_iter()
        .map(|item| {
            MenuItem::new(None, item.label(), Box::new(FlipDetailsItem(item)))
                .switch(choice.shows(item))
        })
        .collect()
}
