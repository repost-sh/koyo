//! One checkout as the app holds it while it's in the sidebar: git opened on it, its project
//! watching it, and its changes read again as it's written to (`koyo_checkout::Kept`: only what
//! the watcher says was touched; every other file keeps the counts it had), for how many files
//! changed and the lines they add and remove. What's written is said ([`Written`]), so what shows one of
//! its files reads it again; what shows the checkout observes it, and none reaches another.

mod sight;

use std::path::PathBuf;
use std::sync::Arc;

use futures::StreamExt as _;
use gpui_kit::gpui::{AppContext as _, AsyncApp, Context, EventEmitter, Task, WeakEntity};
pub use koyo_checkout::Touched;
use koyo_checkout::{Kept, Moved, Opened, Read, touched};
use koyo_git::{Checkout as Git, LineCounts};
use koyo_project::{Feed, Project};

use sight::Waits;

use crate::blocking;
use crate::checkouts;

/// `HEAD` moved: the checkout is on another branch or at another commit, as this says.
pub struct HeadMoved(pub Moved);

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
    /// Its changes, once git's open on it.
    kept: Option<Kept>,
    /// Reads `HEAD` again after it was touched ([`HeadMoved`]).
    reading_head: Option<Task<()>>,
    /// Its project once git's open, which the changes follow.
    project: Option<Arc<Project>>,
    waits: Waits,
    reading: Option<Task<()>>,
    /// Takes what the checkout's project reports, which keeps the project open meanwhile.
    _following: Option<Task<()>>,
}

impl Checkout {
    /// Opens the checkout at `root`, which no window selects yet, and starts following its
    /// changes; it reads them once a window that's seen selects it ([`Checkout::show`]).
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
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
            kept: None,
            reading_head: None,
            project: None,
            waits: Waits::default(),
            reading: Some(opening),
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
        self.kept.as_ref().map_or(&[], Kept::files)
    }

    /// The lines added and removed across the files.
    pub fn totals(&self) -> (u32, u32) {
        self.kept.as_ref().map_or((0, 0), Kept::totals)
    }

    /// Its git, once it's open.
    pub fn git(&self) -> Option<Arc<Git>> {
        self.kept.as_ref().map(|kept| Arc::clone(kept.git()))
    }

    /// Runs `work`, which commits, pushes or pulls, in the background, then reads `HEAD` again
    /// rather than waiting for the watcher to say it was touched.
    pub fn run(
        &mut self,
        work: impl FnOnce(&Git) -> koyo_git::Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Task<koyo_git::Result<()>> {
        let Some(git) = self.git() else {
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
    fn opened(&mut self, opened: koyo_git::Result<Opened>, cx: &mut Context<Self>) {
        self.reading = None;
        match opened {
            Err(error) => {
                log::warn!("couldn't open the checkout at {}: {error}", self.root.display());
            }
            Ok(Opened {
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
                self.kept = Some(Kept::new(git, head));
            }
        }
        self.read(cx);
        cx.notify();
    }

    /// What was `touched` in the checkout is said ([`Written`]) and read again.
    pub(crate) fn touched(&mut self, touched: Vec<Touched>, cx: &mut Context<Self>) {
        cx.emit(Written(touched.clone()));
        if self.kept.as_mut().is_some_and(|kept| kept.touched(touched)) {
            self.read_head(cx);
        }
        self.read(cx);
    }

    /// Reads `HEAD` again, whether a person can see the checkout or not, and says it moved if
    /// it's elsewhere now. A read under way gives way to this one.
    fn read_head(&mut self, cx: &mut Context<Self>) {
        let Some(git) = self.git() else {
            return;
        };
        self.reading_head = Some(cx.spawn(async move |this, cx| {
            let head = cx.background_spawn(async move { git.head().ok() }).await;
            this.update(cx, |this, cx| {
                this.reading_head = None;
                if let Some(moved) = this.kept.as_mut().and_then(|kept| kept.head_at(head)) {
                    cx.emit(HeadMoved(moved));
                }
            })
            .ok();
        }));
    }

    /// Reads what's stale, unless a read is under way, which reads again when it's done.
    fn read(&mut self, cx: &mut Context<Self>) {
        if !self.waits.seen() {
            return;
        }
        let Some(reading) = self.kept.as_mut().and_then(Kept::begin) else {
            return;
        };
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = cx.background_spawn(async move { reading.run() }).await;
            this.update(cx, |this, cx| this.read_done(read, cx)).ok();
        }));
    }

    fn read_done(&mut self, read: koyo_git::Result<Read>, cx: &mut Context<Self>) {
        let Some(kept) = &mut self.kept else {
            return;
        };
        let before = kept.totals();
        kept.took(read);
        let totals = kept.totals();
        if totals != before {
            cx.emit(TotalsChanged(totals));
        }
        cx.notify();
        self.read(cx);
    }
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
            if let (Some(why), Some(kept)) = (unwatched, &mut this.kept) {
                kept.unwatched(&why);
            }
            this.touched(burst, cx);
        });
        if passed.is_err() {
            return;
        }
    }
}
