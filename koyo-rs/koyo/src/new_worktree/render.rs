//! How the New Worktree dialog looks: the name, what creating would make, where it's made
//! (**On**, and **Server** under Cloud), the branches to start from, in Cloud the files git
//! ignores that go too and what a base without an environment can't do, and the buttons.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use koyo_git::{NewWorktree, Ref};
use koyo_workspace_control::ENVIRONMENT_BRANCH;

use super::cloud::{On, Primary};
use super::{HEIGHT, NewWorktreeDialog, ON_ROW};
use crate::modal::{self, Button, LINE, SMALL_LINE, Tone, small_line};
use crate::place::HostId;
use crate::shell::moves::servers;
use crate::shell::{self, ellipsized, icon};
use crate::workspace_service::{self, display_on};
use crate::theme;
use crate::toggle::Toggle;

/// How many offered files the dialog lists at most before it scrolls them.
const LISTED: usize = 6;
/// Between one of the dialog's rows and the one before it.
const GAP: f32 = 12.;
/// The height of a row's [`label`].
const LABEL: f32 = 18.;
/// The height of a dialog's [`Button`].
const BUTTON: f32 = 30.;

impl NewWorktreeDialog {
    /// The folder this Mac makes the project's worktrees in, once it said, for a worktree made
    /// on this Mac; none in Cloud, where the server names the container's.
    fn folder(&self, cx: &App) -> Option<PathBuf> {
        match self.on {
            On::Cloud => None,
            On::ThisMac if self.main.host.is_this() => {
                self.project.as_ref().map(|project| project.folder.clone())
            }
            On::ThisMac => {
                let facts = workspace_service::facts(&HostId::This, cx)?;
                Some(facts.worktrees_dir.join(&*self.project_name))
            }
        }
    }

    /// The height that fits what it shows: under Cloud, **Server**, the files offered, and what
    /// a base without an environment can't do, besides the rest; the branches take what's left.
    fn height(&self, cx: &App) -> f32 {
        if self.on == On::ThisMac {
            return HEIGHT + ON_ROW;
        }
        let files = self.files().len().min(LISTED);
        let files = if self.carries_files(cx) && files > 0 {
            GAP + LABEL + 4. + files as f32 * SMALL_LINE
        } else {
            0.
        };
        let no_environment = if self.no_environment().is_some() { GAP + 2. * LINE } else { 0. };
        let offered = if self.environment_offered().is_some() { 4. + BUTTON } else { 0. };
        HEIGHT + 2. * ON_ROW + files + no_environment + offered
    }

    /// What the dialog says of a base with no environment, in Cloud: "main has no .koyo/
    /// environment. An agent can set one up."; and with `koyo/environment`, that it has one, with
    /// **Base on koyo/environment**.
    fn no_environment_row(
        &self,
        p: theme::Palette,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::Div> {
        let said = self.no_environment()?;
        let offered = self.environment_offered().map(|offered| {
            let base_on = format!("Base on {ENVIRONMENT_BRANCH}");
            div()
                .mt(px(4.))
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_1().min_w_0().child(offered))
                .child(
                    Button::new("new-worktree-base-on-environment", base_on, Tone::Plain)
                        .disabled(self.creating)
                        .on_click(cx.listener(|this, _, _, cx| this.base_on_environment(cx))),
                )
        });
        Some(
            div()
                .debug_selector(|| "new-worktree-no-environment".to_owned())
                .mt(px(GAP))
                .px_1()
                .text_color(p.muted)
                .child(said)
                .children(offered),
        )
    }

    /// **On**: this Mac, chosen at first, or Cloud, dimmed with where to add a server while the
    /// person has none; under Cloud, **Server**: each Linux server, the one chosen lit, one that
    /// can't take work dimmed with why.
    fn on_rows(&self, p: theme::Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let cloud_why = self.cloud_why(cx);
        let ons = [(On::ThisMac, "This Mac", None), (On::Cloud, "Cloud", cloud_why)];
        let ons = ons.into_iter().enumerate().map(|(at, (on, name, why))| {
            let chosen = on == self.on;
            pill(("new-worktree-on", at), (name, why), chosen, p).when(
                why.is_none() && !chosen,
                |pill| pill.on_click(cx.listener(move |this, _, _, cx| this.choose(on, cx))),
            )
        });
        let on = div().mt(px(GAP)).child(label("On", p)).child(pills(ons));
        let server = (self.on == On::Cloud).then(|| {
            let chosen = self.server(cx);
            let listed = servers(&HostId::This, cx).into_iter().enumerate().map(|(at, server)| {
                let (id, picked) = (server.id, chosen == Some(server.id));
                let why = server.why.as_deref();
                pill(("new-worktree-server", at), (&server.name, why), picked, p).when(
                    why.is_none() && !picked,
                    |pill| pill.on_click(cx.listener(move |this, _, _, cx| this.pick_server(id, cx))),
                )
            });
            div().mt(px(GAP)).child(label("Server", p)).child(pills(listed))
        });
        div().child(on).children(server)
    }

    /// The files git ignores that go too, each with a tick, for a worktree made on a server,
    /// once the base's host offered them; none when there are none.
    fn offered_files(&self, p: theme::Palette, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let files = self.files();
        if !self.carries_files(cx) || files.is_empty() {
            return None;
        }
        let rows = files.iter().enumerate().map(|(at, (file, on))| {
            small_line().pl(px(2.)).child(
                Checkbox::new(("new-worktree-file", at))
                    .label(SharedString::from(file.path.clone()))
                    .checked(*on)
                    .disabled(self.creating)
                    .on_click(cx.listener(move |this, ticked: &bool, _, cx| {
                        this.tick(at, *ticked);
                        cx.notify();
                    })),
            )
        });
        let list = div()
            .id("new-worktree-files")
            .mt(px(4.))
            .max_h(px(LISTED as f32 * SMALL_LINE))
            .overflow_y_scroll()
            .font_family(p.mono)
            .text_color(p.muted)
            .children(rows);
        let said = label("These files git ignores go too:", p);
        Some(div().mt(px(GAP)).child(said).child(list))
    }

    /// The branch creating would make, under the name, and on this Mac the folder.
    fn preview(&self, p: theme::Palette, cx: &App) -> impl IntoElement {
        let line = |name: IconName, text: String, color| {
            div()
                .h(px(18.))
                .flex()
                .items_center()
                .gap_2()
                .text_xs()
                .text_color(color)
                .child(icon(name, 12.))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis_start()
                        .font_family(p.mono)
                        .child(text),
                )
        };
        let request = self.request(cx);
        let slug = request.as_ref().map(NewWorktree::slug).unwrap_or_default();
        let request = request.filter(|_| !slug.is_empty() || self.existing);
        let made_in = self.folder(cx);
        let known = self.on == On::Cloud || made_in.is_some();
        let branch = match &request {
            Some(request) if known => line(IconName::GitBranch, request.branch(), p.text),
            _ => {
                let prefix = (self.project.as_ref()).and_then(|project| project.prefix.as_ref());
                let prefix = prefix.map_or("…".to_owned(), |prefix| format!("{prefix}/…"));
                line(IconName::GitBranch, prefix, p.muted)
            }
        };
        let folder = (self.on == On::ThisMac).then(|| {
            let folder = match (&request, &made_in) {
                (Some(_), Some(made_in)) => display_on(&HostId::This, &made_in.join(&slug), cx),
                (None, Some(made_in)) => format!("{}/…", display_on(&HostId::This, made_in, cx)),
                (_, None) => "…".to_owned(),
            };
            line(IconName::Folder, folder, p.muted)
        });
        div().px_1().flex().flex_col().child(branch).children(folder)
    }

    fn branch_list(&self, p: theme::Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.shown(cx);
        let default = self
            .project
            .as_ref()
            .and_then(|project| project.default.as_ref());
        let loading = self.project.is_none() && self.error.is_none();
        let empty = match &self.project {
            None if loading => None,
            None => Some("No branches to show."),
            Some(_) if shown.is_empty() => Some("No branch matches."),
            Some(_) => None,
        };
        div()
            .id("new-worktree-branches")
            .flex_1()
            .min_h_0()
            .p_1()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .border_1()
            .border_color(p.hairline)
            .bg(p.raised)
            .overflow_y_scroll()
            .track_scroll(&self.branch_list)
            .relative()
            .when(loading, |list| list.child(modal::spinner(p.muted)))
            .when_some(empty, |list, empty| {
                list.child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(p.muted)
                        .child(empty),
                )
            })
            .children(shown.into_iter().enumerate().map(|(index, branch)| {
                let picked = self.picked.as_ref() == Some(branch);
                let name = match branch {
                    Ref::Local(_) => IconName::GitBranch,
                    Ref::Remote { .. } => IconName::Globe,
                };
                let choice = branch.clone();
                shell::row(("branch", index), picked, p)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.picked = Some(choice.clone());
                        cx.notify();
                    }))
                    .child(div().text_color(p.muted).child(icon(name, 13.)))
                    .child(ellipsized(branch.to_string()).flex_1())
                    .when(default == Some(branch), |row| {
                        row.child(div().text_xs().text_color(p.muted).child("default"))
                    })
            }))
    }
}

impl Render for NewWorktreeDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let fits = self.height(cx);
        if (fits - self.fitted).abs() >= 0.5 {
            self.fitted = fits;
            modal::fit_height(fits, window, cx);
        }
        let p = theme::palette(cx);
        let label = |text: &'static str| label(text, p);
        let main = match self.primary() {
            Primary::Create => Button::new("new-worktree-create", "Create", Tone::Primary)
                .busy(self.creating)
                .disabled(self.ready(cx).is_none())
                .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
            Primary::SetUp => {
                Button::new("new-worktree-set-up", "Set Up Environment", Tone::Primary)
                    .disabled(self.setting_up(cx).is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.set_up(cx)))
            }
        };
        let no_environment = self.no_environment_row(p, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap_2()
                    .child(modal::heading("New worktree"))
                    .child(
                        div()
                            .text_color(p.muted)
                            .child(format!("in {}", self.project_name)),
                    ),
            )
            .child(div().mt(px(14.)).child(modal::field(
                Input::new(&self.name).disabled(self.creating),
                p,
            )))
            .child(div().mt(px(6.)).child(self.preview(p, cx)))
            .child(self.on_rows(p, cx))
            .child(div().mt(px(16.)).child(label(if self.existing {
                "Branch"
            } else {
                "Start from"
            })))
            .child(
                div().mt(px(4.)).child(modal::field(
                    Input::new(&self.filter)
                        .prefix(div().text_color(p.muted).child(icon(IconName::Search, 13.)))
                        .disabled(self.creating),
                    p,
                )),
            )
            .child(
                div()
                    .mt(px(6.))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(self.branch_list(p, cx)),
            )
            .child(
                div()
                    .mt(px(12.))
                    .px_1()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div().flex_1().min_w_0().child("Work on this branch").child(
                            div()
                                .text_xs()
                                .text_color(p.muted)
                                .child("Check it out as it is, instead of branching from it."),
                        ),
                    )
                    .child(
                        Toggle::for_view(
                            "new-worktree-existing",
                            self.existing,
                            cx,
                            |dialog, on| {
                                dialog.existing = on;
                            },
                        )
                        .enabled(!self.creating),
                    ),
            )
            .children(self.offered_files(p, cx))
            .children(no_environment)
            .child(
                modal::footer(self.error.clone(), p)
                    .mt(px(16.))
                    .child(modal::cancel("new-worktree-cancel"))
                    .child(main),
            )
    }
}

/// A pill of **On** or **Server**, `name`, lit when `chosen`; dimmed with `why` it can't be
/// chosen, else to be clicked while it isn't.
fn pill(
    id: (&'static str, usize),
    (name, why): (&str, Option<&str>),
    chosen: bool,
    p: theme::Palette,
) -> Stateful<gpui_kit::Div> {
    let named = name.to_owned();
    let pill = div()
        .id(id)
        .debug_selector(move || format!("{}-{named}", id.0))
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .gap_1()
        .rounded(px(7.))
        .border_1()
        .border_color(p.hairline)
        .when(chosen, |pill| pill.bg(p.selected))
        .child(name.to_owned());
    match why {
        Some(why) => (pill.text_color(p.muted).opacity(0.6))
            .child(div().text_xs().child(format!("· {why}"))),
        None if chosen => pill,
        None => pill.text_color(p.muted).cursor_pointer(),
    }
}

/// A row of pills, wrapping.
fn pills(pills: impl IntoIterator<Item = Stateful<gpui_kit::Div>>) -> gpui_kit::Div {
    div().mt(px(4.)).flex().flex_wrap().gap_1().children(pills)
}

/// The name of one of the dialog's rows, over it.
fn label(text: &'static str, p: theme::Palette) -> gpui_kit::Div {
    div()
        .h(px(LABEL))
        .px_1()
        .text_xs()
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .text_color(p.muted)
        .child(text)
}
