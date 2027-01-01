//! A chat's details (`docs/chat.md` 5.3): where it works and how that's going. Its branch and
//! folder, what's changed there, its subagents, how full its conversation is and how far the plan
//! of its task has come. They're a card in the window's right sidebar (`shell/chat_details.rs`),
//! beside the panes of the tab the chat is in, which shows the card of the chat a person is in;
//! closed, the chat's controls in its pane's header still say how far the plan has come.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyView, App, ClickEvent, Context, Div, ElementId, Entity, Hsla, InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled as _, Window, actions, div, px, relative,
};
use koyo_agent::replica::Replica;
use koyo_agent::words::{NEARLY_FULL, context_line, context_percent};
use koyo_workspace_control::words::checkout as words;
use std::collections::HashMap;
use std::path::PathBuf;

mod artifacts;
mod card;
mod commit_dialog;
mod controls;
mod git_actions;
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

use super::{ChatView, ChatViewEvent};
use crate::checkout::Checkout;
use crate::editor::ShowChangesInTab;
use crate::menu::MenuItem;
use crate::place::Key;
use crate::settings::{self, ChatDetails, DetailsItem, FlipDetailsItem};
use crate::shell::{cut_to_fit, icon};
use crate::theme::{self, Palette};

actions!(chat, [ToggleDetails]);

const ROW_ICON: f32 = 15.;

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

/// The card's parts, one under another, as tall as what they show.
fn card(view: &ChatView, cx: &mut Context<ChatView>) -> AnyElement {
    let p = theme::palette(cx);
    let choice = settings::get(cx).chat_details.clone();
    let replica = view
        .showing()
        .and_then(|shown| shown.thread.read(cx).replica());
    let sections: Vec<Div> = [
        choice
            .shows(DetailsItem::Worktree)
            .then(|| worktree(view, p, cx))
            .flatten(),
        choice
            .shows(DetailsItem::Scripts)
            .then(|| scripts::section(view, p, cx))
            .flatten(),
        choice
            .shows(DetailsItem::Git)
            .then(|| git_actions::rows(view, p, cx))
            .flatten(),
        choice
            .shows(DetailsItem::Changes)
            .then(|| changes(view, p, cx))
            .flatten(),
        orchestrator::section(replica, p, cx),
        choice
            .shows(DetailsItem::Subagents)
            .then(|| subagents::section(view, replica, p, cx))
            .flatten(),
        swarm::section(replica, p, cx),
        artifacts::section(replica, p, cx),
        session_section(view, replica, p, cx),
        choice
            .shows(DetailsItem::Context)
            .then(|| context(replica, p))
            .flatten(),
        progress::section(view, replica, p, cx),
    ]
    .into_iter()
    .flatten()
    .collect();
    div()
        .debug_selector(|| "chat-details-card".into())
        .flex()
        .flex_col()
        .p(px(6.))
        .text_sm()
        .children(sections.into_iter().enumerate().map(|(at, section)| {
            section.when(at > 0, |section| {
                section
                    .mt(px(6.))
                    .pt(px(6.))
                    .border_t_1()
                    .border_color(p.hairline)
            })
        }))
        .into_any_element()
}

/// A line of the card: what marks it, and what it says.
fn row(mark: IconName, p: Palette) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .min_h(px(32.))
        .px(px(10.))
        .rounded(px(8.))
        .text_color(p.text)
        .child(
            div()
                .flex_shrink_0()
                .text_color(p.muted)
                .child(icon(mark, ROW_ICON)),
        )
}

fn clickable(row: Div, id: impl Into<ElementId>, p: Palette) -> Stateful<Div> {
    row.id(id)
        .cursor_pointer()
        .hover(move |row| row.bg(p.hover))
}

fn meta(says: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .flex_shrink_0()
        .text_xs()
        .text_color(color)
        .child(says.into())
}

fn worktree(view: &ChatView, p: Palette, cx: &Context<ChatView>) -> Option<Div> {
    let place = view.details.place.as_ref()?;
    let folder = place.folder.clone();
    let called = if place.is_main {
        "Main checkout".to_owned()
    } else {
        folder
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    };
    let branch = row(IconName::GitBranch, p).child(cut_to_fit(place.branch.clone()));
    let reveal = clickable(
        row(IconName::Folder, p).child(cut_to_fit(called)),
        "chat-details-folder",
        p,
    )
    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.reveal_path(&folder)));
    Some(div().flex().flex_col().child(branch).child(reveal))
}

fn changes(view: &ChatView, p: Palette, cx: &Context<ChatView>) -> Option<Div> {
    let place = view.details.place.as_ref()?;
    let checkout = place.checkout.read(cx);
    let (added, removed) = checkout.totals();
    let files = checkout.files().len();
    let says = words::changes(files);
    let line = row(IconName::FileDiff, p).child(div().flex_1().min_w_0().child(says));
    let line = line
        .when(added > 0, |line| {
            line.child(meta(format!("+{added}"), p.added))
        })
        .when(removed > 0, |line| {
            line.child(meta(format!("−{removed}"), p.danger))
        });
    Some(div().child(
        clickable(line, "chat-details-changes", p)
            .debug_selector(|| "chat-details-changes".into())
            .on_click(|_, window, cx| {
                window.dispatch_action(Box::new(ShowChangesInTab), cx);
            }),
    ))
}

fn session_section(
    view: &ChatView,
    replica: Option<&Replica>,
    p: Palette,
    cx: &Context<ChatView>,
) -> Option<Div> {
    let thread = &replica?.thread;
    let can_fork = thread.session_id.is_some()
        && crate::chat::catalog::capabilities_in(
            view.chats.read(cx).providers().read(cx),
            &thread.provider,
        )
        .fork;
    let has_agent = thread.agent.as_ref().is_some_and(|name| !name.is_empty());
    let has_dirs = !thread.additional_directories.is_empty();
    if !can_fork && !has_agent && !has_dirs {
        return None;
    }
    let mut column = div().flex().flex_col();
    if let Some(agent) = thread.agent.as_ref().filter(|name| !name.is_empty()) {
        column = column.child(
            row(IconName::Bot, p)
                .child(cut_to_fit(agent.clone()).flex_1().min_w_0())
                .child(meta("Agent", p.muted)),
        );
    }
    for dir in &thread.additional_directories {
        let label = std::path::Path::new(dir)
            .file_name()
            .map_or_else(|| dir.clone(), |name| name.to_string_lossy().into_owned());
        column = column.child(
            row(IconName::Folder, p)
                .child(cut_to_fit(label).flex_1().min_w_0())
                .child(meta("Extra", p.muted)),
        );
    }
    if can_fork {
        let line = row(IconName::GitBranch, p).child(div().flex_1().min_w_0().child("Fork chat"));
        column = column.child(
            clickable(line, "chat-details-fork", p).on_click(cx.listener(
                |view, _: &ClickEvent, _, cx| {
                    view.fork_chat(cx);
                },
            )),
        );
    }
    Some(column)
}

fn context(replica: Option<&Replica>, p: Palette) -> Option<Div> {
    let (held, room) = replica?.context()?;
    let percent = context_percent(held, room);
    let color = if percent >= NEARLY_FULL {
        p.danger
    } else {
        p.muted
    };
    let share = f32::from(percent) / 100.;
    let says = meta(context_line(held, room), p.muted);
    Some(gauge("Context", says, share, color, p))
}

/// A section that says how far along something is: its title and what it says of it, over a bar
/// `share` full of `fill`.
fn gauge(title: &'static str, says: impl IntoElement, share: f32, fill: Hsla, p: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(10.))
        .py(px(6.))
        .child(
            div()
                .flex()
                .justify_between()
                .child(div().text_color(p.text).child(title))
                .child(says),
        )
        .child(
            div()
                .h(px(3.))
                .w_full()
                .rounded_full()
                .bg(p.hairline)
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(fill)
                        .w(relative(share)),
                ),
        )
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
