//! The card's git: its branch's pull request, and what can be done next with what's changed. What's
//! known of the branch is read off the main thread, as it asks the remote and GitHub, and goes old
//! after a while. It's read as the card is drawn, which it is in the sidebar of a window seen, so
//! a chat nobody's looking at asks nothing.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{
    AppContext as _, AsyncApp, ClickEvent, Context, Entity, InteractiveElement as _,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, WeakEntity, Window, div,
};
use koyo_checkout::{GOOD_FOR, Known, Moved, Step};
use koyo_git::Checkout as Git;
use koyo_workspace_control::words::checkout::{self as words, counted};
use koyo_workspace_control::{Next, PullRequest, PullRequestState};

use super::super::ChatView;
use super::commit_dialog;
use super::list::{self, Line, PAD, WORDS, aside, clickable, fact, fact_beside, footnote, subheadline};
use crate::checkout::{Checkout, HeadMoved};
use crate::modal;
use crate::settings::{self, DetailsItem};
use crate::theme::Palette;

/// How recent a read has to be for a window active again not to want another: a person may only
/// have been in one of Koyo's own menus or dialogs, which are windows too.
const RECENT: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(super) struct GitState {
    /// What's known of the branch.
    known: Known,
    /// Reads the branch and waits for that to go old; with nothing here, it's to be read.
    fresh: Option<Task<()>>,
    read_at: Option<Instant>,
    /// Whether the branch has commits since that aren't read, which asks nobody.
    committed: bool,
    /// Reads them.
    counting: Option<Task<()>>,
    /// What's being done now, which is all that's done at a time.
    doing: Option<&'static str>,
    error: Option<SharedString>,
    _head: Option<Subscription>,
}

impl GitState {
    /// It's another branch: nothing known of the last one holds.
    pub(super) fn moved(&mut self, checkout: &Entity<Checkout>, cx: &mut Context<ChatView>) {
        *self = GitState {
            doing: self.doing,
            _head: Some(cx.subscribe(checkout, |view, _, HeadMoved(moved), cx| match moved {
                Moved::Branch => went_old(view, cx),
                Moved::Commit => {
                    view.details.git.committed = true;
                    view.card.update(cx, |_, cx| cx.notify());
                }
            })),
            ..GitState::default()
        };
    }
}

/// Reads the branch as the card is drawn, unless what's known of it is still good or nothing
/// would show it: the card leaves its git out, or its window isn't seen. Good, it's still read for
/// the commits made since, asking nobody.
pub(super) fn keep_fresh(view: &mut ChatView, window: &Window, cx: &mut Context<ChatView>) {
    let shown = settings::get(cx).chat_details.shows(DetailsItem::Git);
    let state = &view.details.git;
    let good = state.fresh.is_some() && !state.committed;
    if good || !shown || !crate::sight::window_seen(window) {
        return;
    }
    let Some(git) = view
        .details
        .place
        .as_ref()
        .and_then(|place| place.checkout.read(cx).git())
    else {
        return;
    };
    let state = &mut view.details.git;
    state.committed = false;
    if state.fresh.is_some() {
        state.counting = Some(cx.spawn(async move |this, cx| {
            take(&this, &git, Step::committed(), cx).await;
        }));
        return;
    }
    state.fresh = Some(cx.spawn(async move |this, cx| {
        take(&this, &git, Step::round(), cx).await;
        this.update(cx, |view, _| view.details.git.read_at = Some(Instant::now())).ok();
        cx.background_executor().timer(GOOD_FOR).await;
        this.update(cx, went_old).ok();
    }));
}

/// Takes `step` of reading the branch of `git`, and those after it, each shown as it's taken.
async fn take(this: &WeakEntity<ChatView>, git: &Arc<Git>, step: Step, cx: &mut AsyncApp) {
    let mut next = Some(step);
    while let Some(step) = next {
        let git = Arc::clone(git);
        let found = cx.background_spawn(async move { step.run(&git) }).await;
        let taken = this.update(cx, |view, cx| {
            cx.notify();
            view.details.git.known.take(found)
        });
        next = taken.ok().flatten();
    }
}

/// What's known of the branch is to be read again, the next time the card is drawn: now where a
/// sidebar shows it, and otherwise once one does.
pub(in crate::chat) fn went_old(view: &mut ChatView, cx: &mut Context<ChatView>) {
    view.details.git.fresh = None;
    view.card.update(cx, |_, cx| cx.notify());
}

/// The window's active again: a person may have done something with the branch elsewhere.
pub(in super::super) fn window_active_again(view: &mut ChatView, cx: &mut Context<ChatView>) {
    let recent = view
        .details
        .git
        .read_at
        .is_some_and(|at| at.elapsed() < RECENT);
    if !recent {
        went_old(view, cx);
    }
}

/// Does `does`, called `what`, and says if it went wrong. What's known of the branch is read
/// again after: a push or a pull request moves no `HEAD` for the checkout to say it moved.
fn act(
    view: &mut ChatView,
    what: &'static str,
    does: fn(&Git) -> koyo_git::Result<()>,
    cx: &mut Context<ChatView>,
) {
    let Some(checkout) = view
        .details
        .place
        .as_ref()
        .map(|place| place.checkout.clone())
    else {
        return;
    };
    let git = &mut view.details.git;
    if git.doing.is_some() {
        return;
    }
    git.doing = Some(what);
    git.error = None;
    cx.notify();
    let running = checkout.update(cx, |checkout, cx| checkout.run(does, cx));
    cx.spawn(async move |this, cx| {
        let done = running.await;
        this.update(cx, |view, cx| {
            let git = &mut view.details.git;
            git.doing = None;
            if let Err(error) = done {
                modal::fail(&mut git.error, what, error.message);
            }
            went_old(view, cx);
            cx.notify();
        })
        .ok();
    })
    .detach();
}

/// The branch's lines: its pull request, and what there is to do next with what's committed.
pub(super) fn branch(view: &ChatView, p: Palette, cx: &Context<ChatView>) -> Vec<Line> {
    let Some(standing) = view.details.git.known.standing() else {
        return Vec::new();
    };
    let pull = standing.pull_request.as_ref().map(|pull| pull_request_line(pull, p));
    let next = standing.next().map(|next| next_line(view, next, p, cx));
    pull.into_iter().chain(next).collect()
}

/// The lines under what changed: what commits it, and what went wrong with what was last done.
pub(super) fn work(view: &ChatView, p: Palette, cx: &Context<ChatView>) -> Vec<Line> {
    let Some(place) = view.details.place.as_ref() else {
        return Vec::new();
    };
    let files = place.checkout.read(cx).files().len();
    let commit = (files > 0).then(|| commit_line(files, p, cx));
    let error = view.details.git.error.clone().map(|error| {
        let says = footnote(div()).text_color(p.danger).child(error);
        Line::new(list::line().child(says), PAD)
    });
    commit.into_iter().chain(error).collect()
}

/// How the branch stands, and at its far side what a click does about it, or a spinner while
/// that's being done.
fn next_line(view: &ChatView, next: Next, p: Palette, cx: &Context<ChatView>) -> Line {
    type Does = fn(&Git) -> koyo_git::Result<()>;
    let (what, mark, action, does): (_, _, _, Does) = match next {
        Next::Publish => ("publish", "arrow.up", "Publish", Git::push),
        Next::Push(_) => ("push", "arrow.up", "Push", Git::push),
        Next::Pull(_) => ("pull", "arrow.down", "Pull", Git::pull),
        Next::CreatePullRequest => {
            ("create a pull request", "arrow.triangle.pull", "Create", Git::create_pull_request)
        }
        Next::Diverged { .. } => {
            return Line::new(fact("arrow.up.arrow.down", words::stands(next), p), WORDS);
        }
    };
    let end = if view.details.git.doing == Some(what) {
        list::busy(p)
    } else {
        subheadline(aside(action, p.accent))
    };
    let line = fact_beside(mark, words::stands(next), end, p);
    let line = clickable(line, what, p)
        .debug_selector(move || what.to_owned())
        .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| act(view, what, does, cx)));
    Line::new(line, WORDS)
}

fn commit_line(files: usize, p: Palette, cx: &Context<ChatView>) -> Line {
    let says = format!("Commit {}", counted(files, "file"));
    let line = clickable(fact("checkmark", says, p), "chat-details-commit", p).on_click(
        cx.listener(move |view, _: &ClickEvent, window, cx| commit_files(view, files, window, cx)),
    );
    Line::new(line, WORDS)
}

/// Opens the dialog that commits `files`.
pub(in crate::chat) fn commit_files(
    view: &ChatView,
    files: usize,
    window: &mut Window,
    cx: &mut Context<ChatView>,
) {
    if let Some(place) = &view.details.place {
        commit_dialog::open(files, place.checkout.clone(), window, cx);
    }
}

fn pull_request_line(pull: &PullRequest, p: Palette) -> Line {
    let color = match pull.state {
        PullRequestState::Open => p.added,
        PullRequestState::Draft => p.muted,
        PullRequestState::Merged => p.merged,
        PullRequestState::Closed => p.removed,
    };
    let url = pull.url.clone();
    let stands = subheadline(aside(words::pull_request_stands(pull.state), color));
    let line = fact_beside("arrow.triangle.pull", words::pull_request(pull), stands, p);
    let line = clickable(line, "chat-details-pull-request", p)
        .on_click(move |_, window, cx| crate::chat::open_linked_page(&url, window, cx));
    Line::new(line, WORDS)
}
