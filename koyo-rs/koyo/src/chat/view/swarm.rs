//! The Swarm Board overlay over a chat (`docs/chat.md`): Overview (`plan.json` goal, outcome
//! threads, screenshot timeline), Board (live `#seq` message feed with author/channel filters),
//! and Roster (workers grouped by state with model, workspace, and click-through into each
//! worker's live child chat). Esc or × closes it.

use std::collections::BTreeSet;
use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::text::TextView;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, actions, deferred, div, px,
};
use koyo_agent::swarm::{Swarm, SwarmMember, SwarmMemberState, SwarmPost};

use super::{ChatView, ChatViewEvent};
use crate::shell::{cut_to_fit, icon_button};
use crate::theme::{self, Palette};

actions!(chat, [CloseSwarm]);

const KEYS: &str = "ChatSwarm";
const ROUND: f32 = 16.;
const HEAD: f32 = 44.;

pub(in crate::chat) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseSwarm, Some(KEYS))]);
}

/// Which tab of the Swarm Board overlay is active.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::chat) enum SwarmTab {
    #[default]
    Overview,
    Board,
    Roster,
}

/// State of the Swarm Board overlay while open over a chat.
pub(in crate::chat) struct SwarmOverlay {
    focus: FocusHandle,
    tab: SwarmTab,
    filter: Option<String>,
}

impl ChatView {
    /// Opens the Swarm Board overlay over the chat, or closes it if already open.
    pub(in crate::chat) fn toggle_swarm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.swarm.is_some() {
            self.close_swarm(&CloseSwarm, window, cx);
            return;
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.swarm = Some(SwarmOverlay {
            focus,
            tab: SwarmTab::Overview,
            filter: None,
        });
        cx.notify();
    }

    /// Closes the Swarm Board overlay and restores focus to the chat.
    pub(super) fn close_swarm(
        &mut self,
        _: &CloseSwarm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.swarm = None;
        window.focus(&self.focus_handle(cx), cx);
        cx.notify();
    }

    /// The Swarm Board overlay over the chat, if open.
    pub(super) fn swarm_over(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let overlay = self.swarm.as_ref()?;
        let replica = self.showing()?.thread.read(cx).replica()?;
        let swarm = replica.thread.swarm.as_ref()?;
        let p = theme::palette(cx);
        let head = self.swarm_head(swarm, overlay.tab, p, cx);
        let body = match overlay.tab {
            SwarmTab::Overview => self.swarm_overview(swarm, p, cx),
            SwarmTab::Board => self.swarm_board(swarm, overlay.filter.as_deref(), p, cx),
            SwarmTab::Roster => self.swarm_roster(swarm, p, cx),
        };
        let over = div()
            .id("chat-swarm")
            .debug_selector(|| "chat-swarm".into())
            .track_focus(&overlay.focus)
            .key_context(KEYS)
            .on_action(cx.listener(Self::close_swarm))
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .bg(p.card)
            .child(head)
            .child(
                div()
                    .id("chat-swarm-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(ROUND))
                    .pb(px(ROUND))
                    .child(body),
            );
        Some(deferred(over).with_priority(1).into_any_element())
    }

    fn swarm_head(
        &self,
        swarm: &Swarm,
        active: SwarmTab,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let working = count_state(swarm, SwarmMemberState::Working);
        let waiting = count_state(swarm, SwarmMemberState::Waiting);
        let summary = format!("{working} working · {waiting} waiting · {} posts", swarm.posts.len());
        let close = icon_button("chat-swarm-close", IconName::X, "Close", cx)
            .small()
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_swarm(&CloseSwarm, window, cx);
            }));
        let tab = |id: &'static str, label: &'static str, kind: SwarmTab| {
            pill(id, label, active == kind, p)
                .px_2p5()
                .py_1()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if let Some(overlay) = &mut this.swarm {
                        overlay.tab = kind;
                        cx.notify();
                    }
                }))
        };
        div()
            .h(px(HEAD))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .pl(px(ROUND))
            .pr_2()
            .border_b_1()
            .border_color(p.hairline)
            .child(cut_to_fit(swarm.title.clone()).text_sm().text_color(p.text))
            .child(div().flex_1().min_w_0().text_xs().text_color(p.muted).child(summary))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(tab("swarm-tab-overview", "Overview", SwarmTab::Overview))
                    .child(tab("swarm-tab-board", "Board", SwarmTab::Board))
                    .child(tab("swarm-tab-roster", "Roster", SwarmTab::Roster)),
            )
            .child(close)
    }

    fn swarm_overview(&self, swarm: &Swarm, p: Palette, cx: &Context<Self>) -> Div {
        let mut column = div().flex().flex_col().gap_3().pt_3();
        if let Some(goal) = &swarm.goal {
            column = column.child(
                div()
                    .p_3()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.wash_line)
                    .bg(p.faint_wash)
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_sm().text_color(p.text).child(goal.title.clone()))
                    .when(!goal.line.is_empty(), |card| {
                        card.child(div().text_xs().text_color(p.muted).child(goal.line.clone()))
                    }),
            );
        }
        if !swarm.threads.is_empty() {
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_xs().text_color(p.muted).child("Workstreams"))
                    .children(swarm.threads.iter().map(|thread| {
                        let members = thread.members.join(", ");
                        div()
                            .p_2p5()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(p.hairline)
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_sm().text_color(p.text).child(thread.title.clone()))
                            .when(!thread.goal.is_empty(), |card| {
                                card.child(div().text_xs().text_color(p.muted).child(thread.goal.clone()))
                            })
                            .when(!members.is_empty(), |card| {
                                card.child(div().text_xs().text_color(p.muted).child(members))
                            })
                    })),
            );
        }
        if !swarm.screenshots.is_empty() {
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_xs().text_color(p.muted).child("Screenshots"))
                    .children(swarm.screenshots.iter().enumerate().map(|(at, shot)| {
                        let path = PathBuf::from(&shot.path);
                        let label = format!("#{} · {} · {}", shot.seq, shot.author, shot.caption);
                        div()
                            .id(("swarm-shot", at))
                            .cursor_pointer()
                            .px_2p5()
                            .py_1p5()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(p.hairline)
                            .hover(move |el| el.bg(p.hover))
                            .text_xs()
                            .text_color(p.text)
                            .child(label)
                            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                                cx.emit(ChatViewEvent::OpenFile(path.clone()));
                            }))
                    })),
            );
        }
        column
    }

    fn swarm_board(
        &self,
        swarm: &Swarm,
        filter: Option<&str>,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let authors: BTreeSet<&str> = swarm.posts.iter().map(|post| post.author.as_str()).collect();
        let chip = |id: SharedString, label: String, target: Option<String>| {
            pill(id, label, filter == target.as_deref(), p)
                .px_2()
                .py_0p5()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if let Some(overlay) = &mut this.swarm {
                        overlay.filter.clone_from(&target);
                        cx.notify();
                    }
                }))
        };
        let filters = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .pt_3()
            .pb_2()
            .child(chip("swarm-filter-all".into(), "All".to_owned(), None))
            .children(authors.into_iter().map(|author| {
                chip(
                    SharedString::from(format!("swarm-filter-{author}")),
                    author.to_owned(),
                    Some(author.to_owned()),
                )
            }));
        let posts = swarm
            .posts
            .iter()
            .rev()
            .filter(|post| filter.is_none_or(|name| post.author == name))
            .map(|post| board_post(post, p));
        div().flex().flex_col().gap_2().child(filters).children(posts)
    }

    fn swarm_roster(&self, swarm: &Swarm, p: Palette, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_3()
            .children(swarm.members.iter().enumerate().map(|(at, member)| {
                self.roster_row(at, member, p, cx)
            }))
    }

    fn roster_row(
        &self,
        at: usize,
        member: &SwarmMember,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let state = state_label(member.state);
        let dot_color = match member.state {
            SwarmMemberState::Working => p.added,
            SwarmMemberState::Waiting => p.waiting,
            SwarmMemberState::Stopped | SwarmMemberState::Killed => p.muted,
        };
        let meta = [
            Some(state.to_owned()),
            member.model.clone(),
            member
                .workspace
                .as_deref()
                .filter(|w| *w != "inherit")
                .map(|w| format!("workspace:{w}")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        let card = div()
            .id(("swarm-member", at))
            .p_2p5()
            .rounded(px(8.))
            .border_1()
            .border_color(p.hairline)
            .bg(p.faint_wash)
            .flex()
            .items_center()
            .gap_2p5()
            .child(div().size(px(8.)).rounded_full().bg(dot_color).flex_shrink_0())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().text_sm().text_color(p.text).child(member.name.clone()))
                    .child(div().text_xs().text_color(p.muted).child(meta))
                    .when_some(member.task.clone(), |col, task| {
                        col.child(cut_to_fit(task).text_xs().text_color(p.text))
                    }),
            );
        let card = if let Some(thread_id) = member.thread_id.clone() {
            card.cursor_pointer()
                .hover(move |el| el.bg(p.hover))
                .child(div().text_xs().text_color(p.muted).child("Open"))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.swarm = None;
                    this.open_subagent(&thread_id, window, cx);
                }))
        } else {
            card
        };
        div().child(card)
    }
}

fn pill(
    id: impl Into<ElementId>,
    label: impl IntoElement,
    selected: bool,
    p: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .rounded(px(6.))
        .text_xs()
        .bg(if selected { p.selected } else { p.faint_wash })
        .text_color(if selected { p.text } else { p.muted })
        .hover(move |el| el.bg(p.hover))
        .child(label)
}

fn board_post(post: &SwarmPost, p: Palette) -> Div {
    let header = match &post.channel {
        Some(ch) => format!("#{} · {} · #{ch}", post.seq, post.author),
        None => format!("#{} · {}", post.seq, post.author),
    };
    div()
        .p_2p5()
        .rounded(px(8.))
        .border_1()
        .border_color(p.hairline)
        .bg(p.faint_wash)
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_xs().text_color(p.text).child(header))
                .when_some(post.at.clone(), |row, at| {
                    row.child(div().text_xs().text_color(p.muted).child(at))
                }),
        )
        .child(
            div()
                .text_xs()
                .text_color(p.text)
                .child(TextView::markdown(
                    SharedString::from(format!("swarm-post-body-{}", post.seq)),
                    post.text.clone(),
                )),
        )
}

/// Counts members currently in `state`.
pub(in crate::chat) fn count_state(swarm: &Swarm, state: SwarmMemberState) -> usize {
    swarm.members.iter().filter(|member| member.state == state).count()
}

fn state_label(state: SwarmMemberState) -> &'static str {
    match state {
        SwarmMemberState::Working => "Working",
        SwarmMemberState::Waiting => "Waiting",
        SwarmMemberState::Stopped => "Stopped",
        SwarmMemberState::Killed => "Retired",
    }
}
