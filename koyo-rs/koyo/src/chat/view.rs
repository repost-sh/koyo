//! A chat tab: the timeline, and what floats over it (`docs/chat.md` 5.3). The two are views of
//! their own, each drawn only for its own changes; this is what's left: where they go, the pill
//! back to the end, and the older runs as the top gets near (`scrolling.rs`). Its details are a
//! card the window shows in its right sidebar (`details`). What floats is among the window's
//! overlays, drawn over the timeline. That draws
//! this view again for any change under it (a deferred element's reads aren't told apart), so
//! it's kept to very little.

pub(super) mod artifact;
mod context_menu;
pub(super) mod details;
pub(super) mod floating;
pub(super) mod library;
pub(super) mod picture;
pub(super) mod picture_menu;
mod scrolling;
pub(super) mod swarm;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::message_scroller::MessageScrollerState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, ExternalPaths, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, SharedString,
    StyleRefinement, Styled as _, Subscription, Task, Window, div, px,
};
use koyo_agent::ids::ThreadId;
use koyo_agent::replica::Replica;

use super::{Chats, ChatsEvent};
use super::composer::{ChatComposer, ComposerEvent};
use super::rewind;
use super::subagent_bar::{KEYS, OpenParent, SubagentBar, WentToParent};
use super::thread::ChatThread;
use super::timeline::{GoBackTo, OpenSubagent, Timeline, TimelineSource};
use crate::place::WorktreeId;
use crate::settings::{self, ProjectScript};
use crate::shell::with_menu;
use crate::theme;
use details::{Details, Workplace};
use floating::{CARD_GUESS, Floating};

/// What the shell hears from a chat tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatViewEvent {
    /// The first send made the chat's thread.
    Created(ThreadId),
    /// A person forked the chat into a new branched thread to open in its own tab.
    Forked {
        id: ThreadId,
        cwd: PathBuf,
        provider: String,
    },
    /// The chat's provider changed (before the first message, or when loaded from its thread).
    ProviderChanged(String),
    /// A person opened a file the chat changed.
    OpenFile(PathBuf),
    /// A person ran one of the project's scripts, for the checkout at `folder`.
    RunScript {
        script: ProjectScript,
        folder: PathBuf,
    },
}

/// A chat a tab has on show, or under what's on show: its timeline and where it scrolled to.
pub(super) struct Shown {
    id: ThreadId,
    pub(super) thread: Entity<ChatThread>,
    pub(super) timeline: Entity<Timeline>,
    pub(super) scroller: Entity<MessageScrollerState>,
    /// Whether there may be older runs than those held, and they aren't being asked for.
    can_fetch_older: bool,
    /// What takes the composer's place, in a subagent's chat.
    bar: Option<Entity<SubagentBar>>,
    _following: Vec<Subscription>,
}

pub struct ChatView {
    pub(super) chats: Entity<Chats>,
    cwd: PathBuf,
    /// The tab's chat, once it has one, then the subagents' chats a person went into, each over
    /// the one it was started from.
    shown: Vec<Shown>,
    pub(super) composer: Entity<ChatComposer>,
    /// How tall the composer last was, which the timeline's end clears.
    composer_height: Pixels,
    /// Whether the pill back to the end shows.
    pill: bool,
    /// Waits to show the pill.
    showing_pill: Option<Task<()>>,
    /// What says where the chat works: its card, which the window's right sidebar shows, and the
    /// card's controls in the pane's header.
    details: Details,
    header: Entity<details::Controls>,
    card: Entity<details::Card>,
    /// The prompt floating over the timeline, and how tall its card was last laid out.
    pub(super) floating: Option<Floating>,
    card_height: Rc<Cell<Pixels>>,
    /// How far that card is above where it floats: as far as a person scrolled down and not back
    /// up since, all out of sight at first. How far down the list was when last looked at, and how
    /// many times a person had scrolled it then: only what they scroll moves the card.
    hidden: Pixels,
    scrolled_to: Pixels,
    hand_scrolls: u64,
    /// The picture open over the chat.
    pub(super) picture: Option<picture::Opened>,
    /// The chat's library open over it, and its pictures as its host listed them.
    pub(super) library: Option<library::Library>,
    /// The Swarm Board overlay open over the chat, if any.
    pub(super) swarm: Option<swarm::SwarmOverlay>,
    /// The Artifact preview overlay open over the chat, if any.
    pub(super) artifact: Option<artifact::ArtifactOverlay>,
    listed: library::Listed,
    in_sight: bool,
    /// The chat a person has before them, the window in front.
    seeing: Option<ThreadId>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ChatViewEvent> for ChatView {}

impl ChatView {
    /// The chat `thread`, or a new one on `provider`, of `chats`' host, in the worktree `at`, by
    /// its id and its folder there, which says where it is as `place`.
    pub fn new(
        chats: Entity<Chats>,
        at: (WorktreeId, PathBuf),
        place: SharedString,
        thread: Option<ThreadId>,
        provider: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        chats.update(cx, Chats::connect);
        let provider = (thread.as_ref())
            .and_then(|id| chats.read(cx).summary(id).map(|s| s.provider.clone()))
            .unwrap_or(provider);
        let opened = thread.map(|id| chats.update(cx, |chats, cx| chats.thread(&id, cx)));
        let cwd = at.1.clone();
        let (c_chats, c_opened) = (chats.clone(), opened.clone());
        let composer = cx.new(|cx| {
            ChatComposer::new(c_chats, at, place, provider, c_opened, window, cx)
        });
        let this = cx.weak_entity();
        let header = {
            let this = this.clone();
            cx.new(|_| details::Controls::new(this))
        };
        let card = cx.new(|_| details::Card::new(this));
        let subscriptions = vec![
            cx.subscribe_in(&composer, window, |view, _, event, window, cx| {
                view.composer_said(event, window, cx);
            }),
            cx.observe_drawing_window_activation(|view, window, cx| {
                if window.is_window_active() {
                    details::window_active_again(view, cx);
                } else {
                    view.look_away(cx);
                }
            }),
            settings::on_change(cx, Self::float),
            cx.subscribe(&chats, |view, _, event, cx| {
                if matches!(event, ChatsEvent::Reached) {
                    view.ask_pictures_again(cx);
                }
            }),
        ];
        let mut view = ChatView {
            chats,
            cwd,
            shown: Vec::new(),
            composer,
            composer_height: Pixels::ZERO,
            pill: false,
            showing_pill: None,
            details: Details::default(),
            header,
            card,
            floating: None,
            card_height: Rc::new(Cell::new(px(CARD_GUESS))),
            hidden: Pixels::MAX,
            scrolled_to: Pixels::ZERO,
            hand_scrolls: 0,
            picture: None,
            library: None,
            swarm: None,
            artifact: None,
            listed: library::Listed::default(),
            in_sight: true,
            seeing: None,
            _subscriptions: subscriptions,
        };
        if let Some(thread) = opened {
            view.show(thread, None, window, cx);
        }
        view
    }

    fn composer_said(
        &mut self,
        event: &ComposerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ComposerEvent::Sent => {
                if let Some(shown) = self.showing() {
                    shown
                        .scroller
                        .update(cx, MessageScrollerState::scroll_to_end);
                }
            }
            ComposerEvent::Created(thread, id) => {
                self.show(thread.clone(), None, window, cx);
                cx.emit(ChatViewEvent::Created(id.clone()));
            }
            ComposerEvent::PictureClicked(file) => {
                self.open_picture(picture::Album::Draft, file.clone(), window, cx);
                return;
            }
            ComposerEvent::ProviderChanged(provider) => {
                cx.emit(ChatViewEvent::ProviderChanged(provider.clone()));
                return;
            }
        }
        cx.notify();
    }

    /// Puts `thread` over what's on show, its timeline following it and `bar` in the composer's
    /// place, if it has one.
    fn show(
        &mut self,
        thread: Entity<ChatThread>,
        bar: Option<Entity<SubagentBar>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (cwd, inset) = (self.cwd.to_string_lossy().into(), self.inset());
        let catalog = self.composer.read(cx).catalog.clone();
        let composer = self.composer.read(cx).focus_handle(cx);
        let scroller = cx.new(|cx| MessageScrollerState::new(0, cx));
        let timeline = {
            let source = TimelineSource {
                chats: self.chats.clone(),
                thread: thread.clone(),
                catalog,
            };
            let scroller = scroller.clone();
            cx.new(|cx| Timeline::new(source, scroller, cwd, composer, inset, cx))
        };
        if !self.in_sight {
            timeline.update(cx, |timeline, cx| timeline.set_in_sight(false, cx));
        }
        let mut following = vec![
            cx.subscribe(&timeline, |_, _, event: &ChatViewEvent, cx| {
                cx.emit(event.clone());
            }),
            cx.subscribe_in(&timeline, window, Self::went_into),
            cx.subscribe_in(&timeline, window, Self::went_back),
            cx.subscribe_in(&timeline, window, Self::picture_clicked),
            cx.observe(&scroller, |view, _, cx| view.scrolled(cx)),
        ];
        if let Some(bar) = &bar {
            following.push(cx.subscribe_in(
                bar,
                window,
                |view, _, _: &WentToParent, window, cx| {
                    view.came_back(window, cx);
                },
            ));
        }
        if let Some(under) = self.showing() {
            under
                .timeline
                .update(cx, |timeline, cx| timeline.set_covered(true, cx));
        }
        self.shown.push(Shown {
            id: thread.read(cx).id().clone(),
            thread,
            timeline,
            scroller,
            can_fetch_older: true,
            bar,
            _following: following,
        });
    }

    /// A person went for a subagent's chat, which takes the place of what's on show.
    fn went_into(
        &mut self,
        _: &Entity<Timeline>,
        event: &OpenSubagent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let OpenSubagent(id) = event;
        self.open_subagent(id, window, cx);
    }

    fn went_back(
        &mut self,
        timeline: &Entity<Timeline>,
        event: &GoBackTo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let GoBackTo(run) = event;
        let thread = timeline.read(cx).thread.read(cx).id().clone();
        let (chats, composer) = (self.chats.clone(), self.composer.clone());
        rewind::confirm(chats, composer, thread, run.clone(), window, cx);
    }

    /// Thread `id`, a subagent's, takes the place of what's on show.
    fn open_subagent(&mut self, id: &ThreadId, window: &mut Window, cx: &mut Context<Self>) {
        let thread = self.chats.update(cx, |chats, cx| chats.thread(id, cx));
        let bar = {
            let (thread, chats) = (thread.clone(), self.chats.clone());
            let catalog = self.composer.read(cx).catalog.clone();
            cx.new(|cx| SubagentBar::new(thread, catalog, chats, cx))
        };
        self.show(thread, Some(bar), window, cx);
        self.showing_changed(window, cx);
    }

    /// Back in the chat under the subagent's.
    fn came_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shown.pop();
        if let Some(under) = self.showing() {
            under
                .timeline
                .update(cx, |timeline, cx| timeline.set_covered(false, cx));
        }
        self.showing_changed(window, cx);
    }

    /// Another chat's on show: the pill was the last one's. A subagent's bar takes the keys, so
    /// Esc comes back from it; back in the chat under it, the prompt is left alone
    /// (`shell/keys.rs`), and the window has them once the bar is gone.
    fn showing_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pill = false;
        self.showing_pill = None;
        self.floating = None;
        self.hidden = Pixels::MAX;
        if let Some(shown) = self.shown.last() {
            let scroller = shown.scroller.read(cx);
            (self.scrolled_to, self.hand_scrolls) =
                (scroller.scroll_offset(), scroller.hand_scrolls());
        }
        if let Some(bar) = self.bar() {
            window.focus(&bar.read(cx).focus_handle(cx), cx);
        }
        cx.notify();
    }

    #[cfg(test)]
    pub(super) fn details_folder(&self) -> Option<PathBuf> {
        self.details.folder()
    }

    /// Where the chat works, as the shell says.
    pub(super) fn set_place(&mut self, place: Workplace, cx: &mut Context<Self>) {
        if self.details.set_place(place, cx) {
            cx.notify();
        }
    }

    /// What's on show is seen, if the window's in front; and as a person comes back to it, what was
    /// said meanwhile is marked. Only a chat whose tab is shown is drawn, and every change of its
    /// summary draws it again.
    fn note_seen(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(shown) = self.showing().filter(|_| window.is_window_active()) else {
            return;
        };
        let (id, thread) = (shown.id.clone(), shown.thread.clone());
        let unread = (self.chats.read(cx).summary(&id)).is_some_and(|summary| summary.unread);
        let chats = self.chats.clone();
        if self.seeing.as_ref() == Some(&id) {
            if unread {
                cx.defer(move |cx| chats.update(cx, |chats, cx| chats.saw(&id, cx)));
            }
            return;
        }
        self.look_away(cx);
        self.seeing = Some(id);
        if unread || thread.read(cx).replica().is_none_or(Replica::has_news) {
            cx.defer(move |cx| chats.update(cx, |chats, cx| chats.came_back(&thread, cx)));
        }
    }

    /// The person looks at the chat they saw no more: all that was said until now they've seen.
    fn look_away(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.seeing.take() else {
            return;
        };
        let news = |shown: &Shown| {
            shown.id == id && shown.thread.read(cx).replica().is_some_and(Replica::has_news)
        };
        if self.shown.iter().any(news) {
            let chats = self.chats.clone();
            cx.defer(move |cx| chats.update(cx, |chats, cx| chats.saw(&id, cx)));
        }
    }

    /// The chat on show, a subagent's if a person went into one.
    pub(super) fn showing(&self) -> Option<&Shown> {
        self.shown.last()
    }

    /// The chat went out of sight, or came back in: out of sight, its timelines keep up with
    /// nothing their threads do, and take in what happened meanwhile once it's back.
    pub(super) fn set_in_sight(&mut self, in_sight: bool, cx: &mut Context<Self>) {
        self.in_sight = in_sight;
        if !in_sight {
            self.look_away(cx);
        }
        for shown in &self.shown {
            (shown.timeline).update(cx, |timeline, cx| timeline.set_in_sight(in_sight, cx));
        }
    }

    /// The bar on show, which is where the composer would be.
    fn bar(&self) -> Option<&Entity<SubagentBar>> {
        self.showing().and_then(|shown| shown.bar.as_ref())
    }

    /// The composer, unless a bar takes its place.
    pub(super) fn composer_on_show(&self) -> Option<&Entity<ChatComposer>> {
        self.bar().is_none().then_some(&self.composer)
    }
}

impl Focusable for ChatView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.bar() {
            Some(bar) => bar.read(cx).focus_handle(cx),
            None => self.composer.read(cx).focus_handle(cx),
        }
    }
}

impl Render for ChatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        details::follow(window, cx);
        self.note_seen(window, cx);
        cx.defer_in(window, |this, _, cx| this.float(cx));
        let timeline = (self.showing()).map(|shown| {
            let list = (shown.timeline.clone()).cached(StyleRefinement::default().size_full());
            div().absolute().inset_0().child(list)
        });
        let chat = div()
            .id("chat")
            .debug_selector(|| "chat".into())
            .relative()
            .size_full()
            .on_action(cx.listener(Self::on_picture));
        self.step_pictures(window, cx);
        if self.picture.is_some() {
            cx.defer_in(window, Self::ready_pages);
        }
        if let Some(picture) = self.picture_shown(window, cx) {
            return chat.child(picture);
        }
        chat.text_color(theme::palette(cx).text)
            .when(self.bar().is_some(), |chat| {
                chat.key_context(KEYS)
                    .on_action(cx.listener(|this, _: &OpenParent, window, cx| {
                        this.came_back(window, cx);
                    }))
            })
            .on_drop(cx.listener(|this, dropped: &ExternalPaths, _, cx| {
                if let Some(composer) = this.composer_on_show() {
                    composer.update(cx, |composer, cx| {
                        composer.attach_paths(dropped.paths(), cx);
                    });
                }
            }))
            .map(|chat| with_menu(chat, context_menu::menu))
            .children(timeline)
            .children(self.floating_prompt(cx))
            .children(self.scroll_pill(cx))
            .child(self.composer_in_place(cx))
            .children(self.library_over(cx))
            .children(self.swarm_over(cx))
            .children(self.artifact_over(cx))
    }
}
