//! Add Server over SSH (`docs/remote.md` 8, 10.2; `docs/cloud.md` 6.6): one sheet over Settings,
//! through its steps. Ask takes the destination as `ssh` takes it, kept for the next time, with
//! Copy Command for a shell the person has on the server already; either way the script calls
//! the server by the destination's host. Add runs the enrolment command over SSH in a terminal
//! of this Mac's shown in the sheet (`terminal`), where SSH and the script ask what they ask;
//! then the sheet waits for the code the command carries to admit the server, which the
//! gateway's feed says by the code's id, whether the server joins the pool with it or was in it
//! already, as a server added again is. What it says is a checklist (`shell::checklist`): the
//! server waited for, a spinner turning, then a check that it joined; and Cloud there as the app
//! follows it (`workspace_service::cloud`): being prepared, each step it took checked under it
//! and the one it's at turning, or, where it isn't ready, an X on the preparation and on the step
//! it failed at, why under them, the lines that let its containers through a firewall, Copy, and
//! Try Again. Once the server answers, Cloud there not ready is prepared again from its start,
//! once, as Try Again does: the script may have just repaired what kept it from being ready, as
//! Incus that didn't answer, which the workspace service of an earlier Add Server found before.
//! It says it's ready for Cloud once it is: a green check over the terminal that got it there, so
//! the end reads as the success it is. What each step says is `crate::remote_access::enrolment`'s.
//! Once it's ready, Next goes on to pairing it with this Mac's Claude accounts (`pairing`), in a
//! dialog of its own, where the Mac keeps one it isn't paired with. The sheet is held: only its
//! own Close, Done or Next closes it, which asks first while a terminal's program runs, and
//! ending it ends that terminal.

mod closing;
mod cloud;
mod terminal;
#[cfg(test)]
mod tests;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Div, Entity, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, SharedString,
    Styled as _, Subscription, Window, div, px,
};
use koyo_gateway_control::{CodeId, DeviceId};
use koyo_workspace_control::Readiness;

use crate::accounts;
use crate::blocking;
use crate::checklist::Line;
use crate::hosts::{Host, Hosts};
use crate::modal::{self, Button, FIELD, FOOTER, HEADING_LINE, PADDING, SMALL_LINE, Tone};
use crate::place::HostId;
use crate::remote_access::enrolment::{self, Enrolment, Stage};
use crate::remote_access::remote_access;
use crate::settings;
use crate::shell::checklist::{self, Scale, checklist};
use crate::shell::icon;
use crate::theme::{self, Palette};
use crate::workspace_service;
use closing::Closing;
use terminal::Held;

const WIDTH: f32 = 720.;
const GAP: f32 = 10.;
/// How high the sheet is while it asks for the destination: its heading, the field and its
/// label, two lines of what it adds, and the footer.
const ASKING: f32 =
    2. * PADDING + HEADING_LINE + GAP + SMALL_LINE + GAP + FIELD + GAP + 2. * SMALL_LINE + GAP
        + FOOTER;
/// How high it is from then on: a terminal in it and its checklist under it, or, the command
/// copied, the checklist alone, with room for every line it may grow to.
const RUNNING: f32 = 560.;
/// How large the check is that says the host is ready.
const CHECK: f32 = 36.;

/// Opens Add Server over SSH over `window`.
pub(super) fn open(window: &mut Window, cx: &mut App) {
    modal::open_held(WIDTH, ASKING, window, cx, AddHost::new);
}

pub(super) struct AddHost {
    pub(super) stage: Stage,
    pub(super) destination: Entity<InputState>,
    /// The terminal shown: the enrolment's.
    terminal: Option<Held>,
    /// Whether the host the code admitted is being asked whether it waits for a login.
    asking: bool,
    /// What the sheet closes for, while the person is asked whether to though a terminal's
    /// program runs.
    closing: Option<Closing>,
    /// Whether the command is being made.
    making: bool,
    /// Why the last act failed.
    pub(super) said: Option<SharedString>,
    _subscriptions: [Subscription; 4],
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
        let changed = cx.observe(&remote_access(cx), |this, _, cx| this.follow_host(cx));
        let paired = cx.observe(&accounts::accounts(cx), |_, _, cx| cx.notify());
        AddHost {
            stage: Stage::Ask,
            destination,
            terminal: None,
            asking: false,
            closing: None,
            making: false,
            said: None,
            _subscriptions: [
                entered,
                changed,
                paired,
                workspace_service::observe_with(cx, Self::prepare_again),
            ],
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
        let host = enrolment::host_of(&destination).to_owned();
        self.make(host, window, cx, move |this, enrolment, window, cx| {
            this.run(&destination, enrolment, window, cx);
        });
    }

    /// Copies the enrolment command for the destination typed, for a shell the person has on the
    /// host, and waits for its code to admit the host.
    fn copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.making || !matches!(self.stage, Stage::Ask) {
            return;
        }
        let Some(destination) = self.typed(cx) else {
            return;
        };
        let host = enrolment::host_of(&destination).to_owned();
        self.make(host, window, cx, move |this, enrolment, window, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(enrolment.command));
            this.copied(&destination, enrolment.code, window, cx);
        });
    }

    /// The command for `destination`, carrying the code `code`, was copied: the sheet waits for
    /// the code to admit the host, as high as it is from then on, its checklist where a terminal
    /// would be.
    pub(super) fn copied(
        &mut self,
        destination: &str,
        code: CodeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stage = Stage::started(destination, code, true);
        modal::fit_height(RUNNING, window, cx);
        cx.notify();
    }

    /// Makes the enrolment command for the host the person named `host`, then has `then` take
    /// it, with its code's id; why it couldn't be made is said.
    fn make(
        &mut self,
        host: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Enrolment, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let making = remote_access(cx).read(cx).enrolment_command(host, cx);
        (self.making, self.said) = (true, None);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let made = making.await;
            (this.update_in(cx, |this, window, cx| {
                this.making = false;
                match made {
                    Ok(enrolment) => then(this, enrolment, window, cx),
                    Err(why) => this.said = Some(why.into()),
                }
                cx.notify();
            }))
            .ok();
        })
        .detach();
    }

    /// Shows `enrolment`'s command run over SSH to `destination` in a terminal of this Mac's, in
    /// its home.
    fn run(
        &mut self,
        destination: &str,
        enrolment: Enrolment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let client = Hosts::global(cx).get(&HostId::This).and_then(Host::terminals).cloned();
        let (Some(client), Some(home)) = (client, dirs::home_dir()) else {
            self.said = Some("Koyo's terminals aren't running on this Mac.".into());
            return;
        };
        let program = enrolment::over_ssh(destination, enrolment.command);
        let request = enrolment::terminal(program, home);
        self.show(client, request, window, cx);
        self.stage = Stage::started(destination, enrolment.code, true);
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

    /// The terminal shown says its program ended: the enrolment waits no more for it.
    pub(super) fn terminal_ended(&mut self, cx: &mut Context<Self>) {
        self.stage.ended();
        cx.notify();
    }

    /// Follows the host the command's code admitted, as remote access changes: the host, once
    /// the gateway's feed says the code admitted it, whether it joined the pool with it or was in
    /// it already; then, until it answers, whether it waits for a login after a restart.
    fn follow_host(&mut self, cx: &mut Context<Self>) {
        if let Some(code) = self.stage.code()
            && let Some((member, joined)) = remote_access(cx).read(cx).admitted(code)
        {
            self.stage.admitted(member, joined);
        }
        let Some(device) = self.stage.host() else {
            return;
        };
        if matches!(self.stage, Stage::Admitted { .. }) {
            self.ask_host(device, cx);
        }
        cx.notify();
    }

    /// Asks the host `device` whether it waits for a login after a restart, once the hosts
    /// registry has it; asked again as remote access changes until it answers.
    fn ask_host(&mut self, device: DeviceId, cx: &mut Context<Self>) {
        if self.asking {
            return;
        }
        let host = Hosts::global(cx).get(&HostId::Member(device));
        let Some(workspace) = host.and_then(Host::workspace).cloned() else {
            return;
        };
        self.asking = true;
        let asking = blocking::spawn(cx.background_executor(), move |_| {
            workspace.facts().map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let heard = asking.await;
            (this.update(cx, |this, cx| {
                this.asking = false;
                match heard {
                    Ok(facts) => {
                        this.stage.heard(facts.waits_for_login);
                        this.prepare_again(cx);
                    }
                    Err(why) => log::info!("remote access: the host the code admitted didn't answer yet: {why}"),
                }
                cx.notify();
            }))
            .ok();
        })
        .detach();
    }

    /// Has the server that answered prepare for Cloud again, as Try Again does, where its stage
    /// says to (`Stage::prepares_again`).
    fn prepare_again(&mut self, cx: &mut Context<Self>) {
        let cloud = self.cloud(cx).cloned();
        if self.stage.prepares_again(cloud.as_ref()) {
            self.try_again(cx);
        }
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
        let cloud = self.cloud(cx).cloned();
        let cloud = cloud.as_ref();
        let lines = self.stage.lines(cloud);
        let done = self.stage.done(cloud);
        let body = match (&self.stage, &self.terminal) {
            (Stage::Ask, _) => self.asking_for_destination(cx).into_any_element(),
            (_, Some(terminal)) if done => terminal.element(Some(ready(lines, p)), p),
            (_, None) if done => div().flex_1().child(ready(lines, p)).into_any_element(),
            (_, Some(terminal)) => div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(px(GAP))
                .child(terminal.element(None, p))
                .child(says(&lines, cloud, p))
                .into_any_element(),
            (_, None) => div().flex_1().child(says(&lines, cloud, p)).into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close(Closing::Only, window, cx);
                }
            }))
            .child(modal::heading("Add Server over SSH"))
            .child(body)
            .child(self.footer(cloud, done, cx))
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
            .child(checklist::waited(&adds, Scale::Small, p).text_color(p.muted))
    }

    /// The footer: Ask's buttons; once the command ran, Copy while Cloud there, `cloud`, wants
    /// its firewall's lines and Try Again while it isn't ready, and Close, or Done once the
    /// sheet is `done`; or, asked whether to close, the question.
    fn footer(
        &self,
        cloud: Option<&Readiness>,
        done: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = theme::palette(cx);
        if let Some(closing) = self.closing {
            let running = (self.terminal.as_ref()).map_or_else(String::new, |held| held.name(cx));
            let asked = format!("{running} is still running. Closing ends what's running.");
            return modal::footer(Some(asked.into()), p)
                .child(
                    Button::new("remote-access-add-host-keep", "Cancel", Tone::Plain).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.closing = None;
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    Button::new("remote-access-add-host-end", "Close", Tone::Danger)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.close(closing, window, cx);
                        })),
                );
        }
        let footer = modal::footer(self.said.clone(), p);
        if !matches!(self.stage, Stage::Ask) {
            let closing = self.ending(done, cx);
            let button = match (closing, done) {
                (Closing::Pairing, _) => Button::new("remote-access-add-host-next", "Next", Tone::Primary),
                (Closing::Only, true) => Button::new("remote-access-add-host-close", "Done", Tone::Plain),
                (Closing::Only, false) => Button::new("remote-access-add-host-close", "Close", Tone::Plain),
            };
            return footer.children(self.cloud_buttons(cloud, cx)).child(button.on_click(
                cx.listener(move |this, _, window, cx| this.close(closing, window, cx)),
            ));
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

/// The server is ready for Cloud, said as the success it is: a green check, that it's ready
/// under it, and under that whatever else the sheet says, `lines`. It covers the terminal that
/// got it there, or, the command copied and no terminal shown, stands where the terminal would.
fn ready(lines: Vec<Line>, p: Palette) -> Div {
    let mut said = lines.into_iter().map(|line| line.words);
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

/// What the sheet says, `lines`, a checklist; and under it, while Cloud on the server the code
/// admitted, `cloud`, wants them, the lines that let its containers through its firewall.
fn says(lines: &[Line], cloud: Option<&Readiness>, p: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(GAP))
        .child(checklist(lines, p))
        .children(cloud::rules(cloud, p))
}
