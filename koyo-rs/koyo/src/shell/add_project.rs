//! Adding a project on another host (`docs/remote.md` 6.1, 7.2), as its section's row asks
//! (`projects::AddProject`): there's no picking a folder of another machine, so the person types
//! its path as it is there, `~` for the host's home as the host says it (`on_host`). **Add** hands
//! it to the host's workspace service: the dialog closes once the host lists the project, selected
//! under the host's heading, and stays saying what the host said when it refuses.

use std::path::{Component, Path, PathBuf};

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, WeakEntity, Window, div, px,
};
use koyo_workspace_control::ClientError;

use super::Shell;
use crate::hosts::Hosts;
use crate::modal::{self, Button, FIELD, FOOTER, PADDING, SMALL_LINE, Tone};
use crate::place::HostId;
use crate::theme;

#[cfg(test)]
mod tests;

const WIDTH: f32 = 400.;
const GAP: f32 = 8.;
/// Between the field and the footer.
const BETWEEN: f32 = 14.;

/// Opens the dialog that adds a project on `host`, a member, over `window`, unless the host is
/// gone.
pub(crate) fn open(shell: WeakEntity<Shell>, host: HostId, window: &mut Window, cx: &mut App) {
    let Some(name) = Hosts::global(cx).get(&host).map(|host| host.name().to_owned()) else {
        return;
    };
    let title: SharedString = format!("Add Project on {name}").into();
    let heading = modal::heading_height(&title, WIDTH, window);
    let height = 2. * PADDING + heading + GAP + SMALL_LINE + GAP + FIELD + BETWEEN + FOOTER;
    modal::open(WIDTH, height, window, cx, move |window, cx| {
        AddProjectDialog::new(shell, (host, title), window, cx)
    });
}

pub struct AddProjectDialog {
    shell: WeakEntity<Shell>,
    host: HostId,
    title: SharedString,
    /// The folder on the host, as the person types it.
    pub(crate) path: Entity<InputState>,
    /// What the host said as it refused the last one.
    pub(crate) refused: Option<SharedString>,
    adding: bool,
    _entered: Subscription,
}

impl AddProjectDialog {
    fn new(
        shell: WeakEntity<Shell>,
        (host, title): (HostId, SharedString),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let path = cx.new(|cx| InputState::new(window, cx).placeholder("~/src/app"));
        path.focus_handle(cx).focus(window, cx);
        let _entered = cx.subscribe_in(&path, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.add(window, cx);
            }
        });
        AddProjectDialog {
            shell,
            host,
            title,
            path,
            refused: None,
            adding: false,
            _entered,
        }
    }

    /// Hands the folder typed to the host: the dialog closes once the host lists the project,
    /// selected, or says what the host said.
    pub(crate) fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.path.read(cx).value().trim().to_owned();
        if self.adding || typed.is_empty() {
            return;
        }
        let host = self.host;
        let adding = self.shell.update(cx, |shell, cx| {
            shell.add_project_at(host, PathBuf::from(typed), true, cx)
        });
        let Ok(adding) = adding else {
            return;
        };
        (self.adding, self.refused) = (true, None);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let added = adding.await;
            (this.update_in(cx, |this, window, cx| {
                this.adding = false;
                match added {
                    Ok(_) => modal::dismiss(window, cx),
                    Err(refused) => modal::fail(&mut this.refused, "add the project", refused),
                }
                cx.notify();
            }))
            .ok();
        })
        .detach();
    }
}

impl Render for AddProjectDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let label = modal::small_line().text_color(p.muted).child("Path");
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(modal::heading(self.title.clone()))
            .child(div().mt(px(GAP)).child(label))
            .child(div().mt(px(GAP)).child(modal::field(Input::new(&self.path), p)))
            .child(div().flex_1())
            .child(
                modal::footer(self.refused.clone(), p)
                    .child(modal::cancel("add-project-cancel"))
                    .child(
                        Button::new("add-project", "Add", Tone::Primary)
                            .busy(self.adding)
                            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                    ),
            )
    }
}

/// `typed` as a path on the host: `~` its home there, which `home` asks of it, only when it's
/// needed; any other path as it is, for the host to take or refuse.
pub(crate) fn on_host(
    typed: &Path,
    home: impl FnOnce() -> Result<PathBuf, ClientError>,
) -> Result<PathBuf, ClientError> {
    let mut parts = typed.components();
    if parts.next() != Some(Component::Normal("~".as_ref())) {
        return Ok(typed.to_owned());
    }
    let (home, rest) = (home()?, parts.as_path());
    Ok(if rest.as_os_str().is_empty() {
        home
    } else {
        home.join(rest)
    })
}
