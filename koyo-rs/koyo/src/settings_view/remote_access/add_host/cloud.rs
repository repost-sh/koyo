//! Cloud on the server Add Server over SSH added (`docs/cloud.md` 6.6), as the app follows it
//! (`workspace_service::cloud`): what the sheet reads of it; while a firewall cuts its containers
//! off, the lines that let them through, which Copy copies; and Try Again, which has the server
//! prepare for Cloud again from its start.

use gpui_kit::{
    App, ClipboardItem, Context, Div, ParentElement as _, SharedString, Styled as _, div, px,
};
use koyo_workspace_control::Readiness;

use super::{AddHost, GAP};
use crate::modal::{Button, Tone};
use crate::place::HostId;
use crate::remote_access::enrolment;
use crate::theme::Palette;
use crate::workspace_service;

impl AddHost {
    /// Cloud on the server the code admitted, as the app follows it, once it's heard.
    pub(super) fn cloud<'a>(&self, cx: &'a App) -> Option<&'a Readiness> {
        let device = self.stage.host()?;
        let cloud = workspace_service::cloud(&HostId::Member(device), cx)?;
        Some(&cloud.readiness)
    }

    /// Copies the lines that let the server's containers through its firewall, while Cloud there
    /// wants them.
    pub(super) fn copy_rules(&mut self, cx: &mut Context<Self>) {
        if let Some(rules) = self.cloud(cx).and_then(enrolment::rules) {
            cx.write_to_clipboard(ClipboardItem::new_string(rules.join("\n")));
        }
    }

    /// Has the server the code admitted prepare for Cloud again from its start: Try Again
    /// (`workspace_service::try_again`). Why it couldn't be asked is said.
    pub(super) fn try_again(&mut self, cx: &mut Context<Self>) {
        let Some(device) = self.stage.host() else {
            return;
        };
        let trying = workspace_service::try_again(HostId::Member(device), cx);
        self.said = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let tried = trying.await;
            (this.update(cx, |this, cx| {
                this.said = tried.err().map(SharedString::from);
                cx.notify();
            }))
            .ok();
        })
        .detach();
    }

    /// The footer's buttons for Cloud on the server the code admitted, `cloud`: Copy while it
    /// wants its firewall's lines, and Try Again while it isn't ready.
    pub(super) fn cloud_buttons(
        &self,
        cloud: Option<&Readiness>,
        cx: &mut Context<Self>,
    ) -> Vec<Button> {
        let copies = cloud.and_then(enrolment::rules).is_some();
        let tries = cloud.is_some_and(enrolment::tries_again);
        let host = self.stage.host().map(HostId::Member);
        let trying = host.is_some_and(|host| workspace_service::trying(&host, cx));
        let copy = copies.then(|| {
            Button::new("remote-access-add-host-copy-rules", "Copy", Tone::Plain)
                .on_click(cx.listener(|this, _, _, cx| this.copy_rules(cx)))
        });
        let try_again = tries.then(|| {
            Button::new("remote-access-add-host-try-again", "Try Again", Tone::Plain)
                .busy(trying)
                .on_click(cx.listener(|this, _, _, cx| this.try_again(cx)))
        });
        copy.into_iter().chain(try_again).collect()
    }
}

/// The lines that let the server's containers through its firewall, a line each in a box of
/// code, while Cloud there, `cloud`, wants them.
pub(super) fn rules(cloud: Option<&Readiness>, p: Palette) -> Option<Div> {
    let rules = cloud.and_then(enrolment::rules)?;
    Some(
        div()
            .p(px(GAP))
            .rounded(px(8.))
            .border_1()
            .border_color(p.hairline)
            .bg(p.raised)
            .font_family(p.mono)
            .text_xs()
            .children(rules.map(|rule| div().child(rule))),
    )
}
