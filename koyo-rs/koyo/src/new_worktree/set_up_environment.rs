//! Set Up Environment (`docs/cloud.md` 4.2, 6.3): the sheet New Worktree's **Set Up Environment**
//! opens in Cloud for a base with no `.koyo/` environment. It says what an agent will do, on which
//! server, and asks what the agent should know; **Start** has the server make the worktree an
//! agent sets the project's environment up in, on `koyo/environment` from the base, with the files
//! ticked in New Worktree (`create::set_up_on`). The window then shows it with its Environment
//! panel and starts its chat, told "Set up monorepo's environment." and the person's words once its
//! container runs. The sheet is held, as it holds the person's words: a press behind it leaves it
//! open, and Escape or **Cancel** closes it. How it looks is `render`'s.

use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, Focusable as _, SharedString,
    Subscription, WeakEntity, Window,
};
use koyo_git::Ref;

use super::create;
use crate::modal;
use crate::place::{HostId, Key, Seat};
use crate::shell::Shell;

mod render;
#[cfg(test)]
mod tests;

/// How wide the sheet is.
const WIDTH: f32 = 440.;

/// What the sheet sets up.
#[derive(Clone, Debug)]
pub(crate) struct SetUp {
    /// What the project is known by on every host.
    pub key: Key,
    /// The project's main checkout on the host its base is read on.
    pub main: Seat,
    /// The project's name: "monorepo".
    pub name: SharedString,
    /// The server the worktree is made on, and what it's called.
    pub server: (HostId, String),
    /// The branch the environment is set up from.
    pub base: Ref,
    /// The files git ignores in the main checkout that go too.
    pub files: Vec<String>,
}

/// Opens the sheet over `window`, setting up what `setting_up` says for the window `shell`.
pub(crate) fn open(shell: WeakEntity<Shell>, setting_up: SetUp, window: &mut Window, cx: &mut App) {
    let behind = window.window_handle();
    let height = render::height(&setting_up, window);
    modal::open_held(WIDTH, height, window, cx, |window, cx| {
        SetUpSheet::new((shell, behind), setting_up, window, cx)
    });
}

/// The first message the agent is told: "Set up monorepo's environment.", the person's `words`
/// under it when they gave any.
pub(crate) fn first_message(project: &str, words: &str) -> String {
    let said = format!("Set up {project}'s environment.");
    match words.trim() {
        "" => said,
        words => format!("{said}\n\n{words}"),
    }
}

pub(crate) struct SetUpSheet {
    shell: WeakEntity<Shell>,
    /// The window the sheet sits over, which hears if starting fails after the sheet closed.
    behind: AnyWindowHandle,
    setting_up: SetUp,
    /// "Anything the agent should know?"
    words: Entity<TextareaState>,
    starting: bool,
    error: Option<SharedString>,
    _subscriptions: [Subscription; 2],
}

impl SetUpSheet {
    fn new(
        (shell, behind): (WeakEntity<Shell>, AnyWindowHandle),
        setting_up: SetUp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let rows = render::ROWS;
        let words = cx.new(|cx| TextareaState::new(window, cx).auto_grow(rows, rows));
        words.focus_handle(cx).focus(window, cx);
        let sheet = window.window_handle();
        let _subscriptions = [
            cx.subscribe_in(&words, window, |_, _, event, _, cx| {
                if let InputEvent::Change = event {
                    cx.notify();
                }
            }),
            cx.intercept_keystrokes(move |event, window, cx| {
                if event.keystroke.key == "escape" && window.window_handle() == sheet {
                    cx.stop_propagation();
                    modal::dismiss(window, cx);
                }
            }),
        ];
        SetUpSheet {
            shell,
            behind,
            setting_up,
            words,
            starting: false,
            error: None,
            _subscriptions,
        }
    }

    /// **Start**: has the server make the worktree an agent sets the environment up in, then
    /// closes; says why in its footer if it couldn't, or over the window behind once it's gone.
    pub(crate) fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.starting {
            return;
        }
        let words = self.words.read(cx).value();
        let first = first_message(&self.setting_up.name, &words);
        let (shell, behind) = (self.shell.clone(), self.behind);
        self.starting = true;
        self.error = None;
        cx.notify();
        let starting = create::set_up_on(shell, &self.setting_up, (first, behind), cx);
        cx.spawn_in(window, async move |this, cx| {
            let Err(error) = starting.await else {
                this.update_in(cx, |_, window, cx| modal::dismiss(window, cx)).ok();
                return;
            };
            let shown = this.update(cx, |this, cx| {
                this.starting = false;
                modal::fail(&mut this.error, "set up the environment", error.clone());
                cx.notify();
            });
            if shown.is_err() {
                behind
                    .update(cx, |_, window, cx| {
                        modal::alert("Couldn't set up the environment", error, window, cx);
                    })
                    .ok();
            }
        })
        .detach();
    }
}
