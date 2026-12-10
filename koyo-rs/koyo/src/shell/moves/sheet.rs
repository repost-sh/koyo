//! The sheet a move is confirmed in (`docs/hosts.md` 6.2): its title, what goes and what stays,
//! that it waits for its chats while they're at work, the terminals that stop by name, and on a
//! first arrival the ignored files offered, each with a tick. **Move** starts it with the files
//! ticked. It says what the host the worktree is on answered (`asks`), and until it has, that it
//! checks what goes with it, a spinner turning beside that;
//! of a move that can't be made, why, as 4.6 says it, **Move** off: to Cloud, that the worktree
//! has no `.koyo/` environment, or that the server isn't ready, in its readiness's words
//! (`docs/cloud.md` 6.4). **Discard Its Changes** takes its place where a parked copy that changed
//! stops it.

use gpui_kit::component::Disableable as _;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::{
    AnyElement, AnyWindowHandle, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, TextStyle,
    WeakEntity, Window, div, px,
};
use koyo_workspace_control::words::Naming;
use koyo_workspace_control::{Arriving, Asked, Going, OfferedFile, Reason};

use super::asks::{Asks, Move, Said};
use super::words::sheet_lines;
use crate::checklist::{Line, Mark};
use crate::modal::{self, Button, LINE, SMALL_LINE, Tone, small_line};
use crate::shell::Shell;
use crate::shell::checklist::{self, Scale};
use crate::theme;
use crate::wrapped::wrapped_lines;

const WIDTH: f32 = 440.;
const GAP: f32 = 12.;
/// How many offered files the sheet lists at most before it scrolls them.
const LISTED: usize = 8;
/// What it says until the host the worktree is on answers, a spinner turning beside it.
pub(crate) const CHECKING: &str = "Checking what goes with it";

/// Opens the sheet of the move `of` named as `naming` says, over `window`, saying what `asks`
/// holds of it as the host answers.
pub(super) fn open(
    shell: WeakEntity<Shell>,
    (asks, of): (Entity<Asks>, Move),
    naming: Naming,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) {
    let title = heading(&naming);
    let height = 2. * modal::PADDING
        + modal::heading_height(&title, WIDTH, window)
        + GAP
        + LINE
        + GAP
        + modal::FOOTER;
    let behind = window.window_handle();
    modal::open(WIDTH, height, window, cx, |_, cx| {
        MoveSheet::new((shell, behind), (asks, of), naming, cx)
    });
}

/// The sheet's title: "Move fix-login to buildbox?"
fn heading(naming: &Naming) -> SharedString {
    format!("Move {} to {}?", naming.branch, naming.to.within).into()
}

pub(crate) struct MoveSheet {
    shell: WeakEntity<Shell>,
    /// The window the sheet sits over, which **Discard Its Changes** asks over.
    behind: AnyWindowHandle,
    asks: Entity<Asks>,
    of: Move,
    naming: Naming,
    /// The ignored files offered, each ticked or not, once the host offered them.
    files: Option<Vec<(OfferedFile, bool)>>,
    starting: bool,
    error: Option<SharedString>,
    /// The height the dialog was last fitted to.
    fitted: f32,
    _asks: Subscription,
}

impl MoveSheet {
    pub(crate) fn new(
        (shell, behind): (WeakEntity<Shell>, AnyWindowHandle),
        (asks, of): (Entity<Asks>, Move),
        naming: Naming,
        cx: &mut Context<Self>,
    ) -> Self {
        let _asks = cx.observe(&asks, |sheet: &mut Self, _, cx| {
            sheet.take_answer(cx);
            cx.notify();
        });
        let mut sheet = MoveSheet {
            shell,
            behind,
            asks,
            of,
            naming,
            files: None,
            starting: false,
            error: None,
            fitted: 0.,
            _asks,
        };
        sheet.take_answer(cx);
        sheet
    }

    /// Asks over the window the sheet sits over to discard what changed in the copy parked
    /// where the move goes, as **Discard Its Changes** does: the question takes the sheet's
    /// place, and the sheet comes back over that window once they're discarded.
    pub(super) fn discard(&self, cx: &mut Context<Self>) {
        let (shell, of) = (self.shell.clone(), self.of.clone());
        let asked = self.behind.update(cx, |_, window, cx| {
            (shell.update(cx, |shell, cx| shell.ask_to_discard(&of, window, cx))).ok();
        });
        asked.ok();
    }

    /// What the host answered, while it has.
    fn asked<'a>(&self, cx: &'a gpui_kit::App) -> Option<&'a Asked> {
        match self.asks.read(cx).said(&self.of.0)? {
            Said::Asked(asked) => Some(asked),
            Said::Asking | Said::Unasked(_) => None,
        }
    }

    /// How the worktree arrives where the move goes, as the host answered, when it can go.
    fn arrival<'a>(&self, cx: &'a gpui_kit::App) -> Option<&'a Arriving> {
        match self.going(cx)? {
            Going::Arrives { arrival } => Some(arrival),
            Going::Stopped { .. } => None,
        }
    }

    /// Whether **Move** starts it: the host answered that it arrives where it goes. Off while
    /// it's asked, and for a move that can't be made, as for a worktree with no `.koyo/`
    /// environment to Cloud (`docs/cloud.md` 6.4).
    pub(crate) fn movable(&self, cx: &gpui_kit::App) -> bool {
        self.arrival(cx).is_some()
    }

    /// What the host answered of the move's destination, when it answered that it can move.
    fn going<'a>(&self, cx: &'a gpui_kit::App) -> Option<&'a Going> {
        let Asked::Movable { destinations, .. } = self.asked(cx)? else {
            return None;
        };
        (destinations.iter())
            .find(|destination| Some(destination.host) == self.naming.to_device)
            .map(|destination| &destination.going)
    }

    /// Ticks every file a first arrival offers, as they come; an answer asked again keeps the
    /// ticks of the files it offers again.
    fn take_answer(&mut self, cx: &Context<Self>) {
        let Some(Arriving::First { files }) = self.arrival(cx) else {
            return;
        };
        let was = self.files.take().unwrap_or_default();
        let ticked = |file: &OfferedFile| {
            (was.iter()).find(|(offered, _)| offered.path == file.path).is_none_or(|(_, on)| *on)
        };
        self.files = Some(files.iter().map(|file| (file.clone(), ticked(file))).collect());
    }

    fn title(&self) -> SharedString {
        heading(&self.naming)
    }

    /// What it says under its title, as it stands now: what the host answered, or, until it
    /// has, that it checks, beside a spinner.
    pub(crate) fn lines(&self, cx: &gpui_kit::App) -> Vec<Line> {
        match self.asks.read(cx).said(&self.of.0) {
            Some(Said::Asked(asked)) => {
                sheet_lines(&self.naming, asked).into_iter().map(Line::said).collect()
            }
            Some(Said::Unasked(_)) => Vec::new(),
            Some(Said::Asking) | None => vec![Line::marked(Mark::Working, CHECKING)],
        }
    }

    /// The paths of the files ticked.
    pub(crate) fn ticked(&self) -> Vec<String> {
        (self.files.iter().flatten())
            .filter(|(_, on)| *on)
            .map(|(file, _)| file.path.clone())
            .collect()
    }

    /// The files offered, each ticked or not.
    #[cfg(test)]
    pub(crate) fn offered(&self) -> Vec<(String, bool)> {
        (self.files.iter().flatten())
            .map(|(file, on)| (file.path.clone(), *on))
            .collect()
    }

    /// Ticks the offered file at `at`, or unticks it.
    pub(crate) fn tick(&mut self, at: usize, on: bool) {
        if let Some((_, ticked)) = self.files.as_mut().and_then(|files| files.get_mut(at)) {
            *ticked = on;
        }
    }

    /// Why the move can't be made, as the host answered.
    fn unmovable<'a>(&self, cx: &'a gpui_kit::App) -> Option<&'a Reason> {
        match self.asked(cx)? {
            Asked::Unmovable { reason } => Some(reason),
            Asked::Movable { .. } => match self.going(cx)? {
                Going::Stopped { reason } => Some(reason),
                Going::Arrives { .. } => None,
            },
        }
    }

    /// Why asking failed, as the footer says it, or why starting did.
    fn error(&self, cx: &gpui_kit::App) -> Option<SharedString> {
        match self.asks.read(cx).said(&self.of.0) {
            Some(Said::Unasked(why)) => Some(why.clone()),
            _ => self.error.clone(),
        }
    }

    /// The height that fits what it says, each line as it wraps.
    fn height(&self, window: &Window, cx: &gpui_kit::App) -> f32 {
        let width = px(WIDTH - 2. * modal::PADDING);
        let size = window.text_style().font_size.to_pixels(window.rem_size());
        let style = TextStyle::default();
        let lines: f32 = (self.lines(cx).into_iter())
            .map(|line| {
                let marked = line.mark.map_or(0., |_| Scale::Text.indent());
                let width = width - px(marked);
                wrapped_lines(&line.words.into(), &style, size, width, window) as f32 * LINE
            })
            .sum();
        let files = self.files.as_ref().map_or(0., |files| {
            files.len().min(LISTED) as f32 * SMALL_LINE + 4.
        });
        let title = modal::heading_height(&self.title(), WIDTH, window);
        2. * modal::PADDING + title + GAP + lines + files + GAP + modal::FOOTER
    }

    /// Starts the move with the files ticked: done once its host has it under way.
    pub(crate) fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.starting || !self.movable(cx) {
            return;
        }
        let (of, files) = (self.of.clone(), self.ticked());
        let Ok(starting) = self.shell.update(cx, |shell, cx| shell.start_move(&of, files, cx))
        else {
            return;
        };
        self.starting = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let started = starting.await;
            this.update_in(cx, |this, window, cx| match started {
                Ok(_) => modal::dismiss(window, cx),
                Err(error) => {
                    this.starting = false;
                    modal::fail(&mut this.error, "start the move", error);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn files(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let files = self.files.as_ref().filter(|files| !files.is_empty())?;
        let p = theme::palette(cx);
        let rows = files.iter().enumerate().map(|(at, (file, on))| {
            small_line().pl(px(2.)).child(
                Checkbox::new(("move-file", at))
                    .label(SharedString::from(file.path.clone()))
                    .checked(*on)
                    .disabled(self.starting)
                    .on_click(cx.listener(move |this, ticked: &bool, _, cx| {
                        this.tick(at, *ticked);
                        cx.notify();
                    })),
            )
        });
        let list = div()
            .id("move-files")
            .max_h(px(LISTED as f32 * SMALL_LINE))
            .overflow_y_scroll()
            .font_family(p.mono)
            .text_color(p.muted)
            .children(rows);
        Some(list.into_any_element())
    }
}

impl Render for MoveSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let fits = self.height(window, cx);
        if (fits - self.fitted).abs() >= 0.5 {
            self.fitted = fits;
            modal::fit_height(fits, window, cx);
        }
        let p = theme::palette(cx);
        let parked_changed = self.unmovable(cx) == Some(&Reason::ParkedChanged);
        let movable = self.movable(cx);
        let lines = self.lines(cx);
        let lines = lines.iter().map(|line| checklist::waited(line, Scale::Text, p));
        let footer = modal::footer(self.error(cx), p).child(modal::cancel("move-cancel"));
        let footer = if parked_changed {
            footer.child(
                Button::new("move-discard", "Discard Its Changes", Tone::Danger)
                    .on_click(cx.listener(|this, _, _, cx| this.discard(cx))),
            )
        } else {
            footer.child(
                Button::new("move-confirm", "Move", Tone::Primary)
                    .disabled(!movable)
                    .busy(self.starting)
                    .on_click(cx.listener(|this, _, window, cx| this.start(window, cx))),
            )
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(modal::heading(self.title()))
            .child(div().mt(px(GAP)).flex().flex_col().children(lines))
            .children(self.files(cx).map(|files| div().mt(px(4.)).child(files)))
            .child(div().flex_1())
            .child(footer)
    }
}
