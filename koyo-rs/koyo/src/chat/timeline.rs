//! The chat tab's timeline: the rows of its thread in a list that keeps its place. A view of its
//! own, so what's typed in the composer draws none of it and a token none of the composer. A
//! change of structure derives the rows again and replaces only those that differ; a token touches
//! none of this, only its own text (`docs/chat.md` 5.4).

mod derive;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::message_scroller::{MessageScroller, MessageScrollerState};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, IntoElement,
    Pixels, Render, StyleRefinement, Styled as _, Subscription, Task, Window,
};
use koyo_agent::details::patch_of;
use koyo_agent::ids::{ItemId, RunId, ThreadId};
use koyo_agent::methods::{Catalog, ProviderCapabilities, ProviderStatus};
use koyo_agent::model::{Attachment, Hunk, ItemBody, ItemStatus};
use koyo_agent::pictures;
use koyo_agent::replica::Replica;
use koyo_agent::timeline::{Row, RowId, WorkFold, changed, rows};
use koyo_agent::verbosity::{Verbosity, stands_alone};

pub(super) use self::derive::can_go_back;
use self::derive::{prompts, running_item, said};
use super::Chats;
use super::catalog::capabilities_in;
use super::host_files::HostFiles;
use super::output::{PatchColours, patch_colours};
use super::pictures::Holding;
use super::queued::QueuedEdit;
use super::rows::Drawing;
use super::thread::ChatThread;
use super::thumbnails::Thumbnails;
use super::view::ChatViewEvent;
use crate::beat;
use crate::settings::{self, ChatWidth};
use crate::theme;
use crate::theme::fonts::at_chat_size;

/// How long a copy button says it copied.
const COPIED_FOR: Duration = Duration::from_millis(1500);

/// Entities a [`Timeline`] reads from.
pub(super) struct TimelineSource {
    pub(super) chats: Entity<Chats>,
    pub(super) thread: Entity<ChatThread>,
    pub(super) catalog: Entity<Catalog>,
}

pub(super) struct Timeline {
    providers: Entity<Vec<ProviderStatus>>,
    /// Where the files the messages attach are read from: the chats' host's, which is theirs
    /// for as long as they are.
    files: Option<HostFiles>,
    thumbnails: Entity<Thumbnails>,
    pub(super) thread: Entity<ChatThread>,
    /// What the models are called.
    catalog: Entity<Catalog>,
    /// Cached capabilities for this thread's provider so `render` never reads `providers`.
    capabilities: ProviderCapabilities,
    pub(super) scroller: Entity<MessageScrollerState>,
    cwd: Rc<str>,
    /// Who an answer to what's asked is said to.
    pub(super) composer: FocusHandle,
    pub(super) rows: Rc<Vec<Row>>,
    /// The rows of the prompts that head the chat's sections, in order (`docs/chat.md` 5.3).
    pub(super) prompts: Rc<Vec<usize>>,
    /// The pictures each run's tools gave back, which its fold shows.
    pictures: Rc<HashMap<RunId, Vec<Attachment>>>,
    /// The row of the prompt floating over the list, which isn't drawn in its place meanwhile.
    pub(super) floating: Option<usize>,
    /// How much of the work shows, as a person chose.
    verbosity: Verbosity,
    /// How big the text is, in the bits a float compares by, and how wide the column, as a person
    /// chose.
    layout: (u32, ChatWidth),
    /// What a person opened: a long message, a settled run's work, a line of work; or a line of
    /// work that showed more, closed to its line.
    open: Rc<HashSet<RowId>>,
    /// The colours of the diffs worked out so far, by item, and the items they're being worked
    /// out for. A diff shows plain until its colours are.
    pub(super) colours: Rc<HashMap<ItemId, Rc<PatchColours>>>,
    colouring: HashSet<ItemId>,
    /// What the live row shows, and since when.
    pub(super) running: Option<(ItemId, Instant)>,
    /// Whether a subagent runs, which says for how long.
    subagent_running: bool,
    /// Whether another chat is over this one, or the chat is out of sight: either way it has
    /// nothing to keep up with until that's over ([`Timeline::follows`]).
    covered: bool,
    in_sight: bool,
    /// While it follows nothing, each time the thread came to hold more items: how many, and
    /// when. What started meanwhile has run since it came, once the timeline takes it in.
    grew: Vec<(usize, Instant)>,
    /// The next tick of the elapsed time, while something's running.
    ticking: Option<Task<()>>,
    /// What was just copied, until the button stops saying so.
    copied: Option<(ItemId, Task<()>)>,
    /// The room under the last row, for what floats there.
    inset: Pixels,
    /// The queued message being changed where it shows.
    pub(super) queued_edit: Option<QueuedEdit>,
    /// A picture held down.
    pub(super) holding: Holding,
    _following: Subscription,
    _providers: Subscription,
    _choosing: Subscription,
    #[cfg(test)]
    pub(super) renders: usize,
}

impl EventEmitter<ChatViewEvent> for Timeline {}
impl EventEmitter<OpenSubagent> for Timeline {}
impl EventEmitter<GoBackTo> for Timeline {}
impl EventEmitter<OpenPicture> for Timeline {}

/// A person went for the thread of a subagent in the timeline.
pub(super) struct OpenSubagent(pub(super) ThreadId);

/// A person went for the message that started a run in the timeline, to say it again.
pub(super) struct GoBackTo(pub(super) RunId);

/// A person clicked a picture of the chat, the host's file of this name.
pub(super) struct OpenPicture(pub(super) String);

impl Timeline {
    pub(super) fn new(
        source: TimelineSource,
        scroller: Entity<MessageScrollerState>,
        cwd: Rc<str>,
        composer: FocusHandle,
        inset: Pixels,
        cx: &mut Context<Self>,
    ) -> Self {
        let TimelineSource {
            chats,
            thread,
            catalog,
        } = source;
        let (providers, files) = {
            let chats = chats.read(cx);
            (chats.providers().clone(), chats.host_files())
        };
        let following = cx.observe(&thread, |timeline, _, cx| timeline.follow(cx));
        let observing_providers =
            cx.observe(&providers, |timeline, _, cx| timeline.sync_can_rewind(cx));
        let choosing = settings::on_change(cx, |timeline: &mut Self, cx| {
            timeline.verbosity_chosen(cx);
            timeline.layout_chosen(cx);
        });
        let mut timeline = Timeline {
            providers,
            files,
            thumbnails: Thumbnails::new(&chats, cx),
            thread,
            catalog,
            capabilities: ProviderCapabilities::all(),
            scroller,
            cwd,
            composer,
            verbosity: settings::get(cx).chat_verbosity,
            layout: layout(cx),
            rows: Rc::default(),
            prompts: Rc::default(),
            pictures: Rc::default(),
            floating: None,
            open: Rc::default(),
            colours: Rc::default(),
            colouring: HashSet::new(),
            running: None,
            subagent_running: false,
            covered: false,
            in_sight: true,
            grew: Vec::new(),
            ticking: None,
            copied: None,
            inset,
            queued_edit: None,
            holding: Holding::default(),
            _following: following,
            _providers: observing_providers,
            _choosing: choosing,
            #[cfg(test)]
            renders: 0,
        };
        timeline.follow(cx);
        timeline
    }

    fn sync_can_rewind(&mut self, cx: &mut Context<Self>) {
        let capabilities = self
            .thread
            .read(cx)
            .replica()
            .map_or_else(ProviderCapabilities::all, |replica| {
                capabilities_in(self.providers.read(cx), &replica.thread.provider)
            });
        let rewind_changed = self.capabilities.rewind != capabilities.rewind;
        self.capabilities = capabilities;
        if rewind_changed {
            cx.notify();
        }
    }

    /// Whether it keeps up with its thread: nothing's over it and the chat's in sight.
    fn follows(&self) -> bool {
        !self.covered && self.in_sight
    }

    /// Takes in what the thread holds now.
    fn follow(&mut self, cx: &mut Context<Self>) {
        if !self.follows() {
            let held = (self.thread.read(cx).replica()).map_or(0, |replica| replica.items.len());
            if self.grew.last().is_none_or(|(had, _)| held > *had) {
                self.grew.push((held, Instant::now()));
            }
            return;
        }
        let thread = self.thread.read(cx);
        let (replica, back) = (thread.replica(), thread.back());
        let verbosity = self.verbosity;
        let fold = |run: &RunId| {
            if !verbosity.fold_turns {
                WorkFold::None
            } else if self.open.contains(&RowId::Fold(run.clone())) {
                WorkFold::Open
            } else {
                WorkFold::Closed
            }
        };
        let alone = |item: &_| stands_alone(item, verbosity);
        let new = replica.map_or_else(Vec::new, |replica| rows(replica, fold, alone, back));
        let uncoloured = replica.map_or_else(Vec::new, |replica| self.uncoloured(replica));
        let prompts = replica.map_or_else(Vec::new, |replica| prompts(replica, &new));
        let pictures = replica.map_or_else(HashMap::new, pictures::of_work);
        let running = replica.and_then(|replica| running_item(replica, &new));
        self.subagent_running = replica.is_some_and(|replica| {
            (replica.items.iter()).any(|item| {
                matches!(item.body, ItemBody::Subagent(_)) && item.status == ItemStatus::Running
            })
        });
        let came = |index: usize| (self.grew.iter()).find(|(held, _)| *held > index);
        self.running = running.map(|(id, index)| {
            let since = (self.running.as_ref())
                .filter(|(held, _)| *held == id)
                .map(|(_, since)| *since)
                .or_else(|| came(index).map(|(_, came)| *came))
                .unwrap_or_else(Instant::now);
            (id, since)
        });
        self.grew.clear();
        if let Some((replaced, count)) = changed(&self.rows, &new) {
            self.scroller.update(cx, |scroller, cx| {
                scroller.splice(replaced, count, cx);
            });
        }
        self.rows = Rc::new(new);
        self.prompts = Rc::new(prompts);
        self.pictures = Rc::new(pictures);
        self.colour(uncoloured, cx);
        self.follow_queued_edit(cx);
        self.capabilities = self
            .thread
            .read(cx)
            .replica()
            .map_or_else(ProviderCapabilities::all, |replica| {
                capabilities_in(self.providers.read(cx), &replica.thread.provider)
            });
        cx.notify();
    }

    /// The changes the thread holds whose colours nobody's working out yet: each one's item, the
    /// file it changed, and its patch.
    fn uncoloured(&mut self, replica: &Replica) -> Vec<(ItemId, String, Vec<Hunk>)> {
        let mut found = Vec::new();
        for item in &replica.items {
            let ItemBody::Tool(tool) = &item.body else {
                continue;
            };
            let Some(patch) = patch_of(tool).filter(|_| !self.colouring.contains(&item.id)) else {
                continue;
            };
            self.colouring.insert(item.id.clone());
            let file = tool.files.first().unwrap_or(&tool.label).clone();
            found.push((item.id.clone(), file, patch.to_vec()));
        }
        found
    }

    /// Works out the colours of `changes` off the main thread, and draws them once they are.
    fn colour(&mut self, changes: Vec<(ItemId, String, Vec<Hunk>)>, cx: &mut Context<Self>) {
        if changes.is_empty() {
            return;
        }
        let worked_out = cx.background_spawn(async move {
            (changes.into_iter())
                .map(|(id, file, patch)| (id, patch_colours(&file, &patch)))
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let colours = worked_out.await;
            this.update(cx, |timeline, cx| {
                let held = Rc::make_mut(&mut timeline.colours);
                held.extend(
                    colours
                        .into_iter()
                        .map(|(id, colours)| (id, Rc::new(colours))),
                );
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Takes up how much of the work a person now wants to see, which starts over what they opened
    /// and closed against what they had: every row may be another height.
    fn verbosity_chosen(&mut self, cx: &mut Context<Self>) {
        let verbosity = settings::get(cx).chat_verbosity;
        if verbosity == self.verbosity {
            return;
        }
        self.verbosity = verbosity;
        self.open = Rc::default();
        self.follow(cx);
        self.remeasure(cx);
    }

    /// Takes up how big a person now wants the text, or how wide the column: every row may be
    /// another height, or wrap another way.
    fn layout_chosen(&mut self, cx: &mut Context<Self>) {
        let layout = layout(cx);
        if layout == self.layout {
            return;
        }
        self.layout = layout;
        self.remeasure(cx);
        cx.notify();
    }

    /// Has every row measured again.
    fn remeasure(&self, cx: &mut Context<Self>) {
        let count = self.rows.len();
        self.scroller
            .update(cx, |scroller, cx| scroller.remeasure_items(0..count, cx));
    }

    /// Another chat came over this one, or left: once it follows its thread again, what
    /// happened meanwhile is taken in at once.
    pub(super) fn set_covered(&mut self, covered: bool, cx: &mut Context<Self>) {
        self.covered = covered;
        if self.follows() {
            self.follow(cx);
        }
    }

    /// The chat went out of sight, or came back in: as for [`Timeline::set_covered`].
    pub(super) fn set_in_sight(&mut self, in_sight: bool, cx: &mut Context<Self>) {
        self.in_sight = in_sight;
        if self.follows() {
            self.follow(cx);
        }
    }

    /// Opens or closes what goes by `id`, drawn in the row at `index`. A settled run's work is
    /// rows of its own; anything else is the row's, which only changes height.
    pub(super) fn toggle(&mut self, id: RowId, index: usize, cx: &mut Context<Self>) {
        let open = Rc::make_mut(&mut self.open);
        let folds = matches!(id, RowId::Fold(_));
        if !open.remove(&id) {
            open.insert(id);
        }
        if folds {
            self.follow(cx);
        } else {
            self.scroller.update(cx, |scroller, cx| {
                scroller.remeasure_items(index..index + 1, cx);
            });
            cx.notify();
        }
    }

    /// Puts what item `id` says now on the clipboard, and has its button say so for a moment.
    pub(super) fn copy(&mut self, id: ItemId, cx: &mut Context<Self>) {
        let replica = self.thread.read(cx).replica();
        let Some(text) = replica.and_then(|replica| said(replica, &id)) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        let forgets = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            })
            .ok();
        });
        self.copied = Some((id, forgets));
        cx.notify();
    }

    /// The prompt of row `at` floats now, lifted out of its place, and none other does: the
    /// rows it leaves and goes to are drawn again, the same height as they were.
    pub(super) fn set_floating(&mut self, at: Option<usize>, cx: &mut Context<Self>) {
        let was = std::mem::replace(&mut self.floating, at);
        if was == at {
            return;
        }
        self.scroller.update(cx, |scroller, cx| {
            for row in [was, at].into_iter().flatten() {
                scroller.remeasure_items(row..row + 1, cx);
            }
        });
        cx.notify();
    }

    /// The room under the last row is now `inset`.
    pub(super) fn set_inset(&mut self, inset: Pixels, cx: &mut Context<Self>) {
        self.inset = inset;
        let count = self.rows.len();
        self.scroller.update(cx, |scroller, cx| {
            scroller.remeasure_items(count.saturating_sub(1)..count, cx);
        });
        cx.notify();
    }
}

/// The list, with room under its last row for what floats there. That room is the row's and not
/// the list's: what scrolls the list measures it by its rows, without its padding, and jumps by
/// the difference.
impl Render for Timeline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let running = self.running.is_some() || self.subagent_running;
        self.ticking = crate::sight::tick_later(running, window, cx);
        let drawing = self.drawing(cx);
        MessageScroller::new(
            "chat-timeline",
            self.scroller.clone(),
            move |index, _, cx| {
                let row = drawing.row(index, cx);
                at_chat_size(row, cx)
            },
        )
        .jump_button(false)
        .with_list_style(StyleRefinement::default().py_0())
        .with_row_style(StyleRefinement::default().px_0().pb_0())
        .size_full()
    }
}

impl Timeline {
    /// What the rows are drawn from now.
    pub(super) fn drawing(&self, cx: &Context<Self>) -> Drawing {
        Drawing {
            now: chrono::Utc::now(),
            in_front: beat::is_frontmost(cx),
            thread: self.thread.clone(),
            catalog: self.catalog.clone(),
            timeline: cx.weak_entity(),
            rows: Rc::clone(&self.rows),
            prompts: Rc::clone(&self.prompts),
            pictures: Rc::clone(&self.pictures),
            floating: self.floating,
            open: Rc::clone(&self.open),
            verbosity: self.verbosity,
            width: self.layout.1,
            colours: Rc::clone(&self.colours),
            running_since: self.running.as_ref().map(|(_, since)| *since),
            copied: self.copied.as_ref().map(|(id, _)| id.clone()),
            cwd: Rc::clone(&self.cwd),
            earlier: super::rows::earlier_folders(self.thread.read(cx)).into(),
            queued_edit: (self.queued_edit.as_ref())
                .map(|edit| (edit.run.clone(), edit.text.clone())),
            composer: self.composer.clone(),
            files: self.files.clone(),
            thumbnails: self.thumbnails.clone(),
            can_go_back: self.capabilities.rewind
                && self.thread.read(cx).replica().is_some_and(can_go_back),
            inset: self.inset,
            p: theme::palette(cx),
            dark: crate::providers::dark(cx),
        }
    }
}

/// How big a chat's text is and how wide its column, as they're compared for whether every row
/// needs measuring again.
fn layout(cx: &App) -> (u32, ChatWidth) {
    let chosen = settings::get(cx);
    (chosen.fonts.chat_size().to_bits(), chosen.chat_width)
}
