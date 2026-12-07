//! Add Host over SSH (`docs/remote.md` 8, 10.2): one sheet over Settings, through its steps. Ask
//! takes the destination as `ssh` takes it, kept for the next time, with Copy Command for a shell
//! the person has on the host already; Add runs the enrolment command over SSH in a terminal of
//! this Mac's shown in the sheet (`terminal`), where SSH and the script ask what they ask; then
//! the sheet waits for the host to join, asks its agents whether they're signed in, with Sign In
//! running each one's own command in a terminal on that host, shown the same way, and says it's
//! ready: a green check over the terminal that got it there, so the end reads as the success it
//! is. What each step says is `crate::remote_access::enrolment`'s. The sheet is held: only
//! its own Close closes it, which asks first while a terminal's program runs, and ending it ends
//! that terminal.

mod terminal;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Div, ElementId, Entity, Focusable as _,
    FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, Window, div, px,
};
use koyo_agent::protocol::methods::{ProvidersStatus, StatusParams};
use koyo_gateway_control::Member;
use koyo_term_control::Program;

use super::super::components::PillButton;
use crate::blocking;
use crate::hosts::{Host, Hosts};
use crate::modal::{self, Button, FIELD, FOOTER, HEADING_LINE, PADDING, SMALL_LINE, Tone};
use crate::place::HostId;
use crate::remote_access::enrolment::{self, Stage};
use crate::remote_access::{Event, remote_access};
use crate::settings;
use crate::shell::icon;
use crate::theme::{self, Palette};
use terminal::Held;

const WIDTH: f32 = 720.;
const GAP: f32 = 10.;
/// How high the sheet is while it asks for the destination: its heading, the field and its
/// label, two lines of what it adds, and the footer.
const ASKING: f32 =
    2. * PADDING + HEADING_LINE + GAP + SMALL_LINE + GAP + FIELD + GAP + 2. * SMALL_LINE + GAP
        + FOOTER;
/// How high it is from then on, with a terminal in it.
const RUNNING: f32 = 560.;
/// How large the check is that says the host is ready.
const CHECK: f32 = 36.;

/// Opens Add Host over SSH over `window`.
pub(super) fn open(window: &mut Window, cx: &mut App) {
    modal::open_held(WIDTH, ASKING, window, cx, AddHost::new);
}

pub(super) struct AddHost {
    pub(super) stage: Stage,
    pub(super) destination: Entity<InputState>,
    /// The terminal shown: the enrolment's, then a sign-in's.
    terminal: Option<Held>,
    /// The joined host's home, where a sign-in's terminal starts.
    home: Option<PathBuf>,
    /// Whether the joined host is being asked about its agents.
    asking: bool,
    /// Whether the person is asked whether to close though a terminal's program runs.
    closing: bool,
    /// Whether the command is being made.
    making: bool,
    /// Why the last act failed.
    pub(super) said: Option<SharedString>,
    _subscriptions: [Subscription; 3],
}

impl AddHost {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let kept = settings::get(cx).ssh_destination.clone().unwrap_or_default();
        let destination = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("user@host")
                .default_value(kept)
        });
        destination.focus_handle(cx).focus(window, cx);
        let entered = cx.subscribe_in(&destination, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.add(window, cx);
            }
        });
        let access = remote_access(cx);
        let joined = cx.subscribe(&access, |this, _, event, cx| {
            if let Event::Joined(member) = event {
                this.joined(member, cx);
            }
        });
        let changed = cx.observe(&access, |this, _, cx| this.ask_host(cx));
        AddHost {
            stage: Stage::Ask,
            destination,
            terminal: None,
            home: None,
            asking: false,
            closing: false,
            making: false,
            said: None,
            _subscriptions: [entered, joined, changed],
        }
    }

    /// The destination typed, if it's one `ssh` takes; else why not is said.
    fn typed(&mut self, cx: &mut Context<Self>) -> Option<String> {
        let typed = self.destination.read(cx).value().to_string();
        let destination = enrolment::destination(&typed).map(str::to_owned);
        if destination.is_none() {
            self.said = Some("Type where SSH reaches the host, as user@host.".into());
            cx.notify();
        }
        destination
    }

    /// Runs the enrolment command over SSH to the destination typed, in a terminal shown here.
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.making || !matches!(self.stage, Stage::Ask) {
            return;
        }
        let Some(destination) = self.typed(cx) else {
            return;
        };
        let kept = destination.clone();
        settings::update(cx, |settings| settings.ssh_destination = Some(kept));
        self.make(window, cx, move |this, command, window, cx| {
            this.run(&destination, command, window, cx);
        });
    }

    /// Copies the enrolment command, for a shell the person has on the host, and waits for the
    /// host to join.
    fn copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.making || !matches!(self.stage, Stage::Ask) {
            return;
        }
        let typed = self.destination.read(cx).value().to_string();
        let host = enrolment::destination(&typed).map_or_else(|| "the host".to_owned(), str::to_owned);
        self.make(window, cx, move |this, command, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(command));
            this.stage = Stage::started(&host, true);
        });
    }

    /// Makes the enrolment command, then has `then` take it; why it couldn't be made is said.
    fn make(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, String, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let making = remote_access(cx).read(cx).enrolment_command(cx);
        (self.making, self.said) = (true, None);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let made = making.await;
            (this.update_in(cx, |this, window, cx| {
                this.making = false;
                match made {
                    Ok(command) => then(this, command, window, cx),
                    Err(why) => this.said = Some(why.into()),
                }
                cx.notify();
            }))
            .ok();
        })
        .detach();
    }

    /// Shows `command` run over SSH to `destination` in a terminal of this Mac's, in its home.
    fn run(&mut self, destination: &str, command: String, window: &mut Window, cx: &mut Context<Self>) {
        let client = Hosts::global(cx).get(&HostId::This).and_then(Host::terminals).cloned();
        let (Some(client), Some(home)) = (client, dirs::home_dir()) else {
            self.said = Some("Koyo's terminals aren't running on this Mac.".into());
            return;
        };
        let program = enrolment::over_ssh(destination, command);
        let request = enrolment::terminal(enrolment::Running::AddHost, program, home);
        self.show(client, request, window, cx);
        self.stage = Stage::started(destination, true);
    }

    /// Shows the terminal `request` opens with `client`, in place of the one shown.
    fn show(
        &mut self,
        client: std::sync::Arc<koyo_term::TermClient>,
        request: koyo_term_control::OpenRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let held = Held::open(client, request, window, cx);
        self.hold(held, window, cx);
    }

    /// Holds `held` as the terminal shown, the sheet as high as one takes.
    fn hold(&mut self, held: Held, window: &mut Window, cx: &mut Context<Self>) {
        self.terminal = Some(held);
        modal::fit_height(RUNNING, window, cx);
        cx.notify();
    }

    /// The terminal shown says its program ended: the enrolment waits no more for it, and a
    /// sign-in's agent is asked again.
    pub(super) fn terminal_ended(&mut self, cx: &mut Context<Self>) {
        self.stage.ended();
        if matches!(self.stage, Stage::Agents { .. }) {
            self.ask_host(cx);
        }
        cx.notify();
    }

    /// `member` joined the pool: the host waited for, if it's a host, one with an address.
    fn joined(&mut self, member: &Member, cx: &mut Context<Self>) {
        self.stage.joined(member.device, &member.name, member.address.is_some());
        self.ask_host(cx);
        cx.notify();
    }

    /// Asks the host that joined how its agents stand and whether it waits for a login after a
    /// restart, once the hosts registry has it; asked again as remote access changes until it
    /// answers.
    fn ask_host(&mut self, cx: &mut Context<Self>) {
        let device = match &self.stage {
            Stage::Joined { device, .. } | Stage::Agents { device, .. } => *device,
            _ => return,
        };
        if self.asking {
            return;
        }
        let Some(host) = Hosts::global(cx).get(&HostId::Member(device)) else {
            return;
        };
        let (Some(chats), Some(workspace)) = (host.chats().cloned(), host.workspace().cloned())
        else {
            return;
        };
        self.asking = true;
        let asking = blocking::spawn(cx.background_executor(), move |_| {
            let statuses = chats.request::<ProvidersStatus>(&StatusParams { refresh: true });
            (statuses.map_err(|error| error.to_string()))
                .and_then(|statuses| Ok((statuses, workspace.facts().map_err(|error| error.to_string())?)))
        });
        cx.spawn(async move |this, cx| {
            let heard = asking.await;
            (this.update(cx, |this, cx| {
                this.asking = false;
                match heard {
                    Ok((statuses, facts)) => {
                        this.stage.heard(&statuses, facts.waits_for_login);
                        this.home = Some(facts.home);
                    }
                    Err(why) => log::info!("remote access: the host that joined didn't answer yet: {why}"),
                }
                cx.notify();
            }))
            .ok();
        })
        .detach();
    }

    /// Runs the command that signs in the `at`th agent not signed in on the host, in a terminal
    /// on that host shown here.
    fn sign_in(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Stage::Agents {
            device, sign_ins, ..
        } = &self.stage
        else {
            return;
        };
        let Some(sign_in) = sign_ins.get(at).cloned() else {
            return;
        };
        let client = (Hosts::global(cx).get(&HostId::Member(*device))).and_then(Host::terminals);
        let (Some(client), Some(home)) = (client.cloned(), self.home.clone()) else {
            return;
        };
        let request = enrolment::terminal(enrolment::Running::SignIn, Program::Line(sign_in.command), home);
        self.show(client, request, window, cx);
    }

    /// Closes the sheet; while a terminal's program runs, asks first.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.terminal.as_ref().is_some_and(Held::running) && !self.closing {
            self.closing = true;
            return cx.notify();
        }
        modal::dismiss(window, cx);
    }
}

#[cfg(feature = "visual-check")]
impl AddHost {
    /// Shows a terminal's frame, empty as while one opens, as after Add: what the pictures draw
    /// a stage over.
    pub(super) fn show_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let frame = Held::Opening {
            name: String::new(),
            _answer: gpui_kit::Task::ready(()),
        };
        self.hold(frame, window, cx);
    }
}

impl Render for AddHost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let body = match (&self.stage, &self.terminal) {
            (Stage::Ask, _) => self.asking_for_destination(cx).into_any_element(),
            (Stage::Ready { .. }, Some(terminal)) => terminal.element(Some(self.ready(p)), p),
            (Stage::Ready { .. }, None) => div().flex_1().child(self.ready(p)).into_any_element(),
            (_, Some(terminal)) => div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(px(GAP))
                .child(terminal.element(None, p))
                .child(self.lines(cx))
                .into_any_element(),
            (_, None) => div().flex_1().child(self.lines(cx)).into_any_element(),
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
            .child(modal::heading("Add Host over SSH"))
            .child(body)
            .child(self.footer(cx))
    }
}

impl AddHost {
    /// The field, and what this Koyo adds.
    fn asking_for_destination(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let adds = remote_access(cx).read(cx).adds().said();
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .child(modal::small_line().text_color(p.muted).child("Destination"))
            .child(modal::field(Input::new(&self.destination), p))
            .child(div().text_xs().text_color(p.muted).child(adds))
    }

    /// The host is ready, said as the success it is: a green check, that it's ready under it,
    /// and under that whatever else the stage says. It covers the terminal that got it there,
    /// or, the command copied and no terminal shown, stands where the terminal would.
    fn ready(&self, p: Palette) -> Div {
        let mut said = self.stage.said().into_iter();
        div()
            .debug_selector(|| "remote-access-add-host-ready".into())
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .child(icon(IconName::CircleCheck, CHECK).text_color(p.added))
            .children(said.next().map(|ready| {
                div()
                    .pt(px(4.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.text)
                    .child(ready)
            }))
            .children(said.map(|line| div().text_sm().text_color(p.muted).child(line)))
    }

    /// What the stage says, a line each, with Sign In beside each agent not signed in.
    fn lines(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let signs = match &self.stage {
            Stage::Agents { sign_ins, .. } => sign_ins.len(),
            _ => 0,
        };
        div().flex().flex_col().gap(px(4.)).children(
            (self.stage.said().into_iter().enumerate()).map(|(at, line)| {
                let row = div().flex().items_center().gap(px(GAP)).child(
                    div().flex_1().text_sm().text_color(p.text).child(line),
                );
                if at < signs {
                    let id = ElementId::Name(format!("remote-access-sign-in-{at}").into());
                    row.child(PillButton::new(id, "Sign In").on_click(cx.listener(
                        move |this, _, window, cx| this.sign_in(at, window, cx),
                    )))
                } else {
                    row
                }
            }),
        )
    }

    /// The footer: Ask's buttons; Close, or, asked whether to close, the question.
    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        if self.closing {
            let running = (self.terminal.as_ref()).map_or_else(String::new, |held| held.name(cx));
            let asked = format!("{running} is still running. Closing ends what's running.");
            return modal::footer(Some(asked.into()), p)
                .child(
                    Button::new("remote-access-add-host-keep", "Cancel", Tone::Plain).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.closing = false;
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    Button::new("remote-access-add-host-end", "Close", Tone::Danger)
                        .on_click(|_, window, cx| modal::dismiss(window, cx)),
                );
        }
        let footer = modal::footer(self.said.clone(), p);
        if !matches!(self.stage, Stage::Ask) {
            let done = if matches!(self.stage, Stage::Ready { .. }) { "Done" } else { "Close" };
            return footer.child(
                Button::new("remote-access-add-host-close", done, Tone::Plain)
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            );
        }
        let adds = remote_access(cx).read(cx).adds().adds_any();
        footer
            .child(
                Button::new("remote-access-add-host-copy", "Copy Command", Tone::Plain)
                    .disabled(!adds || self.making)
                    .on_click(cx.listener(|this, _, window, cx| this.copy(window, cx))),
            )
            .child(modal::cancel("remote-access-add-host-cancel"))
            .child(
                Button::new("remote-access-add-host-add", "Add", Tone::Primary)
                    .busy(self.making)
                    .disabled(!adds)
                    .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
            )
    }
}
