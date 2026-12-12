//! One checkout as the app holds it while it's in the sidebar: git opened on it, its project
//! watching it, and its changes read again as it's written to (only what the watcher says was
//! touched, `reread`; every other file keeps the counts it had), for how many files changed and
//! the lines they add and remove. What's written is said ([`Written`]), so what shows one of
//! its files reads it again; what shows the checkout observes it, and none reaches another.

mod reread;
mod watch;

use std::mem;
use std::path::PathBuf;
use std::sync::Arc;

use futures::StreamExt as _;
use gpui_kit::gpui::{
    App, AppContext as _, AsyncApp, Context, Entity, EventEmitter, Subscription, Task, WeakEntity,
    Window,
};
use koyo_git::{Change, Checkout as Git, HeadAt, LineCounts};
use koyo_project::{Feed, Project};

use crate::blocking;
use crate::checkouts;
use reread::{Read, Stale, read};
pub use watch::Touched;
use watch::touched;

/// Why reading the changes waits, if it does; it catches up once nothing does.
struct Waits {
    /// The window's out of sight.
    hidden: bool,
    /// Another checkout is selected.
    unselected: bool,
}

impl Waits {
    /// Whether a person can see the checkout: it's selected, in a window seen.
    fn seen(&self) -> bool {
        !self.hidden && !self.unselected
    }
}

/// `HEAD` moved: the checkout is on another branch or at another commit.
pub struct HeadMoved;

impl EventEmitter<HeadMoved> for Checkout {}

/// The lines its changes add and remove came to other numbers: these.
pub struct TotalsChanged(pub (u32, u32));

impl EventEmitter<TotalsChanged> for Checkout {}

/// Files under the checkout were written, or may have been: those these name.
pub struct Written(Vec<Touched>);

impl Written {
    /// Whether the file at `relative`, a path under the checkout, may have been written.
    pub fn covers(&self, relative: &str) -> bool {
        self.0.iter().any(|touched| touched.covers(relative))
    }
}

impl EventEmitter<Written> for Checkout {}

pub struct Checkout {
    root: PathBuf,
    git: Option<Arc<Git>>,
    /// Where `HEAD` was when it was read last, once git's open; none where git couldn't say,
    /// as the changes then can't be read either, which says why.
    head: Option<HeadAt>,
    /// Reads `HEAD` again after it was touched ([`HeadMoved`]).
    reading_head: Option<Task<()>>,
    /// Its project once git's open, which the changes follow.
    project: Option<Arc<Project>>,
    /// What status listed last, the files left out of `files` included.
    listed: Vec<Change>,
    files: Vec<Arc<LineCounts>>,
    /// The lines added and removed across `files`.
    totals: (u32, u32),
    /// Why the checkout couldn't be read, if it couldn't, logged once rather than at each write.
    error: Option<String>,
    /// Whether the platform can't watch the checkout, so its changes are read once, which is
    /// logged once.
    unwatched: bool,
    stale: Stale,
    waits: Waits,
    reading: Option<Task<()>>,
    _visibility: Subscription,
    /// Takes what the checkout's project reports, which keeps the project open meanwhile.
    _following: Option<Task<()>>,
}

impl Checkout {
    /// Opens the checkout at `root`, selected, and starts reading and following its changes.
    pub fn new(root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let _visibility = cx.observe_window_visibility(window, |this, _, window, cx| {
            let hidden = !crate::sight::window_seen(window);
            this.change_waits(|waits| waits.hidden = hidden, cx);
        });
        let path = root.clone();
        let opening = cx.spawn(async move |this, cx| {
            let opened = blocking::spawn(cx.background_executor(), move |may| {
                checkouts::open_git(&path, may)
            })
            .await;
            this.update(cx, |this, cx| this.opened(opened, cx)).ok();
        });
        Checkout {
            root,
            git: None,
            head: None,
            reading_head: None,
            project: None,
            listed: Vec::new(),
            files: Vec::new(),
            totals: (0, 0),
            error: None,
            unwatched: false,
            stale: Stale::everything(),
            waits: Waits {
                hidden: !crate::sight::window_seen(window),
                unselected: false,
            },
            reading: Some(opening),
            _visibility,
            _following: None,
        }
    }

    pub fn root(&self) -> &PathBuf {
        &self.root
    }

    /// Its project, once git's open on it.
    pub fn project(&self) -> Option<&Arc<Project>> {
        self.project.as_ref()
    }

    /// The files changed, each with the lines it adds and removes.
    pub fn files(&self) -> &[Arc<LineCounts>] {
        &self.files
    }

    /// The lines added and removed across the files.
    pub fn totals(&self) -> (u32, u32) {
        self.totals
    }

    /// Changes what reading the changes waits on, and reads them once nothing waits.
    fn change_waits(&mut self, change: impl FnOnce(&mut Waits), cx: &mut Context<Self>) {
        change(&mut self.waits);
        self.read(cx);
    }

    /// Has `this` read its changes only while it's `selected`. It's updated only when it isn't
    /// already in that state.
    pub fn show(this: &Entity<Self>, selected: bool, cx: &mut App) {
        if this.read(cx).waits.unselected != selected {
            return;
        }
        this.update(cx, |checkout, cx| {
            checkout.change_waits(|waits| waits.unselected = !selected, cx);
        });
    }

    /// Its git, once it's open.
    pub fn git(&self) -> Option<Arc<Git>> {
        self.git.clone()
    }

    /// Runs `work`, which commits, pushes or pulls, in the background, then reads `HEAD` again
    /// rather than waiting for the watcher to say it was touched.
    pub fn run(
        &mut self,
        work: impl FnOnce(&Git) -> koyo_git::Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Task<koyo_git::Result<()>> {
        let Some(git) = self.git.clone() else {
            return Task::ready(Ok(()));
        };
        cx.spawn(async move |this, cx| {
            let done = cx.background_spawn(async move { work(&git) }).await;
            let touched = vec![Touched::Head, Touched::Index];
            this.update(cx, |this, cx| this.touched(touched, cx)).ok();
            done
        })
    }

    /// Starts following the checkout through its project, shared with every other window
    /// showing it, once git's open.
    fn opened(&mut self, opened: koyo_git::Result<checkouts::Opened>, cx: &mut Context<Self>) {
        self.reading = None;
        match opened {
            Err(error) => self.failed(error.message),
            Ok(checkouts::Opened {
                git,
                dirs,
                root,
                head,
            }) => {
                let project = checkouts::project(&root, dirs, cx);
                log::info!("following the changes in {}", self.root.display());
                let updates = project.subscribe(Feed::Written);
                self._following =
                    Some(cx.spawn(async move |this, cx| follow(this, updates, cx).await));
                self.project = Some(project);
                self.git = Some(Arc::new(git));
                self.head = head;
            }
        }
        self.read(cx);
        cx.notify();
    }

    /// Reads the changes once rather than as they happen: the platform can't watch the
    /// checkout.
    fn set_unwatched(&mut self, why: &str) {
        if !mem::replace(&mut self.unwatched, true) {
            log::warn!(
                "can't follow the changes in {}, so they're read once: {why}",
                self.root.display()
            );
        }
    }

    /// What was `touched` in the checkout is said ([`Written`]) and read again.
    pub(crate) fn touched(&mut self, touched: Vec<Touched>, cx: &mut Context<Self>) {
        if touched
            .iter()
            .any(|touched| matches!(touched, Touched::Head | Touched::Everything))
        {
            self.read_head(cx);
        }
        cx.emit(Written(touched.clone()));
        self.stale.add(touched);
        self.read(cx);
    }

    /// Reads `HEAD` again, whether a person can see the checkout or not, and says it moved if
    /// it's elsewhere now: a branch written, or the platform losing track of the checkout, may
    /// have left it where it was. A read under way gives way to this one.
    fn read_head(&mut self, cx: &mut Context<Self>) {
        let Some(git) = self.git.clone() else {
            return;
        };
        self.reading_head = Some(cx.spawn(async move |this, cx| {
            let head = cx.background_spawn(async move { git.head().ok() }).await;
            this.update(cx, |this, cx| {
                this.reading_head = None;
                if this.head != head {
                    this.head = head;
                    cx.emit(HeadMoved);
                }
            })
            .ok();
        }));
    }

    /// Reads what's stale, unless a read is under way, which reads again when it's done.
    fn read(&mut self, cx: &mut Context<Self>) {
        if !self.waits.seen() || self.reading.is_some() || self.stale.is_empty() {
            return;
        }
        let Some(git) = self.git.clone() else {
            return;
        };
        let stale = mem::take(&mut self.stale);
        let listed = mem::take(&mut self.listed);
        let files = self.files.clone();
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    let read = read(&git, &stale, &listed, files)?;
                    let totals = totals_of(&read.files);
                    Ok::<_, koyo_git::GitError>((read, totals))
                })
                .await;
            this.update(cx, |this, cx| this.read_done(read, cx)).ok();
        }));
    }

    /// Shows why the changes couldn't be read, logging it once rather than again each time a
    /// write is noticed.
    fn failed(&mut self, error: String) {
        if self.error.as_ref() != Some(&error) {
            log::warn!(
                "couldn't read the changes in {}: {error}",
                self.root.display()
            );
        }
        self.error = Some(error);
    }

    fn read_done(
        &mut self,
        read: koyo_git::Result<(Read, (u32, u32))>,
        cx: &mut Context<Self>,
    ) {
        self.reading = None;
        match read {
            Ok((read, totals)) => {
                self.listed = read.listed;
                self.files = read.files;
                if mem::replace(&mut self.totals, totals) != totals {
                    cx.emit(TotalsChanged(totals));
                }
                self.error = None;
            }
            Err(error) => {
                self.listed.clear();
                self.failed(error.message);
            }
        }
        cx.notify();
        self.read(cx);
    }
}

/// The lines added and removed across `files`.
fn totals_of(files: &[Arc<LineCounts>]) -> (u32, u32) {
    files.iter().fold((0, 0), |(added, removed), file| {
        (added + file.added, removed + file.removed)
    })
}

/// Passes on what the checkout's project reports, as it hands it over: the project gathers a
/// burst of writes into one update, and what comes while a read is under way is read once
/// it's done.
async fn follow(
    this: WeakEntity<Checkout>,
    mut updates: koyo_project::Subscription,
    cx: &mut AsyncApp,
) {
    while let Some(first) = updates.next().await {
        let mut burst = touched(&first);
        let mut unwatched = first.unwatched;
        while let Some(more) = updates.try_next() {
            burst.extend(touched(&more));
            unwatched = more.unwatched.or(unwatched);
        }
        let passed = this.update(cx, |this, cx| {
            if let Some(why) = unwatched {
                this.set_unwatched(&why);
            }
            this.touched(burst, cx);
        });
        if passed.is_err() {
            return;
        }
    }
}
