//! Add Account's token step, and Replace Token: a sheet that runs `claude setup-token` in a
//! terminal of this Mac's (`settings_view::held_terminal`), held as Add Server over SSH's is, with
//! the secret token field under it. The CLI opens the browser to sign in, then prints the token,
//! which the person copies into the field: Koyo never reads what the terminal says. The terminal
//! is given none of the account in use (`Account::Withheld`), so the CLI signs in on its own login,
//! as whichever account the person picks. Add, or Save, keeps the token as the pool's write, its
//! refusal said in place of the note; once the gateway took it, the terminal ends and goes, its
//! daemon keeping nothing of what it printed, and the sheet says so, with Done. A program that
//! ended without a token runs again with Run Again.

use std::path::PathBuf;
use std::sync::Arc;

use futures::FutureExt as _;
use futures::future::LocalBoxFuture;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, SharedString, Styled as _, Subscription, Window, div,
    px,
};
use koyo_accounts::pool::{Email, SetupToken};
use koyo_term::TermClient;
use koyo_term_control::{Account, Naming, OpenRequest, Place, Program};

use crate::accounts::{self, Accounts};
use crate::modal::{self, Button, SMALL_LINE, Tone};
use crate::settings_view::held_terminal::{self, Held, Holds, WIDTH};
use crate::theme::{self, Palette};

/// How high the sheet is: its heading, the terminal, the note and the field under it, and the
/// footer.
const HEIGHT: f32 = 560.;
const GAP: f32 = 10.;

/// What the terminal runs, as the person would type it.
const SETUP_TOKEN: &str = "claude setup-token";

/// Whose token the sheet asks for, and what keeping it does.
pub(super) enum Asks {
    /// A new account's, which keeping it adds.
    Adding(Email),
    /// An account's of the pool, which keeping it gives in place of the one it had.
    Replacing(Email),
}

impl Asks {
    fn email(&self) -> &Email {
        match self {
            Asks::Adding(email) | Asks::Replacing(email) => email,
        }
    }

    pub(super) fn title(&self) -> SharedString {
        match self {
            Asks::Adding(_) => "Add Account".into(),
            Asks::Replacing(email) => format!("Replace Token for {email}").into(),
        }
    }

    /// What the button that keeps the token says.
    fn keeps(&self) -> &'static str {
        match self {
            Asks::Adding(_) => "Add",
            Asks::Replacing(_) => "Save",
        }
    }

    /// What the field's note says.
    pub(super) fn note(&self) -> SharedString {
        let email = self.email();
        let says = format!("Sign in as {email} in the browser {SETUP_TOKEN} opens, then paste");
        format!("{says} the token it prints.").into()
    }

    /// What the sheet says once the token is kept.
    pub(super) fn done(&self) -> String {
        match self {
            Asks::Adding(email) => format!("{email} was added."),
            Asks::Replacing(email) => format!("{email} runs on its new token."),
        }
    }

    /// Keeps `token` in `accounts`: what that started, or why it can't.
    fn keep(
        &self,
        accounts: &Accounts,
        token: &SetupToken,
    ) -> Result<LocalBoxFuture<'static, Result<(), SharedString>>, SharedString> {
        match self {
            Asks::Adding(email) => Ok(accounts.add(email, token)?.boxed_local()),
            Asks::Replacing(email) => Ok(accounts.replace(email, token).boxed_local()),
        }
    }
}

/// What opens the terminal that runs `claude setup-token` in `home`, this Mac's: of no worktree,
/// so no tab adopts it, named after Claude Code's program, and given none of the account in use,
/// so the CLI signs in on its own login rather than say it has one already.
fn request(home: PathBuf) -> OpenRequest {
    let place = Place::NoWorktree { cwd: home };
    let program = Program::Line(SETUP_TOKEN.to_owned());
    OpenRequest {
        account: Account::Withheld,
        ..OpenRequest::new(place, Naming::After("claude".to_owned()), program)
    }
}

/// Opens the sheet over `window`, running `claude setup-token` for what `asks` asks.
pub(super) fn open(asks: Asks, window: &mut Window, cx: &mut App) {
    modal::open_held(WIDTH, HEIGHT, window, cx, |window, cx| {
        let mut sheet = TokenSheet::new(asks, window, cx);
        sheet.run(window, cx);
        sheet
    });
}

pub(super) struct TokenSheet {
    pub(super) asks: Asks,
    /// The terminal shown, until the token is kept.
    terminal: Option<Held>,
    pub(super) token: Entity<InputState>,
    /// Why the token typed wasn't kept, said in place of the note.
    pub(super) refused: Option<SharedString>,
    /// Why the terminal didn't open.
    pub(super) said: Option<SharedString>,
    /// Whether the pool's write of the token is under way.
    pub(super) keeping: bool,
    /// Whether the gateway took the token.
    pub(super) kept: bool,
    /// Whether the person is asked whether to close though the terminal's program runs.
    closing: bool,
    _entered: Subscription,
}

impl TokenSheet {
    fn new(asks: Asks, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let token = cx.new(|cx| {
            (InputState::new(window, cx).masked(true)).placeholder("Token")
        });
        let entered = cx.subscribe_in(&token, window, |this, _, event, _, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.keep(cx);
            }
        });
        TokenSheet {
            asks,
            terminal: None,
            token,
            refused: None,
            said: None,
            keeping: false,
            kept: false,
            closing: false,
            _entered: entered,
        }
    }

    /// Runs `claude setup-token` in a terminal of this Mac's, in place of the one shown; why it
    /// can't is said.
    fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match held_terminal::this_mac(cx) {
            Ok((client, home)) => self.show(client, home, window, cx),
            Err(why) => {
                self.said = Some(why);
                cx.notify();
            }
        }
    }

    /// Shows the terminal that runs `claude setup-token` in `home`, opened with `client`, in place
    /// of the one shown, which ends.
    pub(super) fn show(
        &mut self,
        client: Arc<TermClient>,
        home: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.said = None;
        self.terminal = Some(Held::open(client, request(home), window, cx));
        cx.notify();
    }

    /// Keeps the token typed, for what the sheet asks it for: the pool's write started, or why
    /// it can't be, said in place of the note.
    pub(super) fn keep(&mut self, cx: &mut Context<Self>) {
        if self.keeping || self.kept {
            return;
        }
        let typed = self.token.read(cx).value().trim().to_owned();
        let keeping = (SetupToken::new(&typed, accounts::now()))
            .map_err(|why| SharedString::from(why.to_string()))
            .and_then(|token| self.asks.keep(accounts::accounts(cx).read(cx), &token));
        let keeping = match keeping {
            Ok(keeping) => keeping,
            Err(why) => {
                self.refused = Some(why);
                return cx.notify();
            }
        };
        (self.keeping, self.refused) = (true, None);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let kept = keeping.await;
            (this.update(cx, |this, cx| this.kept(kept, cx))).ok();
        })
        .detach();
    }

    /// The gateway took the token, or says why it didn't, `kept`: taken, the terminal ends and
    /// goes and the sheet says it's done; else why, in place of the note.
    fn kept(&mut self, kept: Result<(), SharedString>, cx: &mut Context<Self>) {
        self.keeping = false;
        match kept {
            Ok(()) => (self.kept, self.terminal) = (true, None),
            Err(why) => self.refused = Some(why),
        }
        cx.notify();
    }

    /// Closes the sheet; while the terminal's program runs, asks first.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.terminal.as_ref().is_some_and(Held::running) && !self.closing {
            self.closing = true;
            return cx.notify();
        }
        modal::dismiss(window, cx);
    }
}

impl Holds for TokenSheet {
    fn held(&mut self) -> &mut Option<Held> {
        &mut self.terminal
    }

    fn ended(&mut self, why: Option<SharedString>, cx: &mut Context<Self>) {
        if why.is_some() {
            self.said = why;
        }
        cx.notify();
    }
}

impl Render for TokenSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let body = if self.kept {
            div().flex_1().child(held_terminal::done([self.asks.done()], p))
        } else {
            self.asking(p)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close(window, cx);
                }
            }))
            .child(modal::heading(self.asks.title()))
            .child(body)
            .child(self.footer(cx))
    }
}

impl TokenSheet {
    /// The terminal, and under it the note and the token's field.
    fn asking(&self, p: Palette) -> Div {
        let terminal = match &self.terminal {
            Some(held) => held.element(None, p),
            None => div().flex_1().into_any_element(),
        };
        let note = self.refused.clone().unwrap_or_else(|| self.asks.note());
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .child(terminal)
            .child(div().text_xs().line_height(px(SMALL_LINE)).text_color(p.muted).child(note))
            .child(
                div()
                    .debug_selector(|| "accounts-token-field".into())
                    .child(modal::field(Input::new(&self.token), p)),
            )
    }

    /// The footer: Run Again once the terminal's program ended, Cancel, and Add or Save; once the
    /// token is kept, Done; or, asked whether to close, the question.
    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let p = theme::palette(cx);
        if self.closing {
            let running = (self.terminal.as_ref()).map_or_else(String::new, |held| held.name(cx));
            let ids = ["accounts-token-stay", "accounts-token-end"];
            let keeps = cx.listener(|this, _, _, cx| {
                this.closing = false;
                cx.notify();
            });
            return held_terminal::asked_to_close(&running, ids, keeps, p);
        }
        if self.kept {
            let done = Button::new("accounts-token-done", "Done", Tone::Primary)
                .on_click(|_, window, cx| modal::dismiss(window, cx));
            return modal::footer(None, p).child(done);
        }
        let ended = !self.terminal.as_ref().is_some_and(Held::running);
        let again = ended.then(|| {
            Button::new("accounts-token-again", "Run Again", Tone::Plain)
                .on_click(cx.listener(|this, _, window, cx| this.run(window, cx)))
        });
        modal::footer(self.said.clone(), p)
            .children(again)
            .child(
                Button::new("accounts-token-cancel", "Cancel", Tone::Plain)
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            )
            .child(
                Button::new("accounts-token-keep", self.asks.keeps(), Tone::Primary)
                    .busy(self.keeping)
                    .on_click(cx.listener(|this, _, _, cx| this.keep(cx))),
            )
    }
}
