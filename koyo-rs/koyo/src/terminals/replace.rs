//! Replacing the app's own daemon of another build with this build's (`docs/terminals.md`
//! 5.1): a view's "Restart terminals" asks for it, the app stops the other build's daemon,
//! and every view of this machine's terminals it turned away tries again, starting this build's.
//! Only this machine's daemon can be another build's, and only its own type replaces it
//! (`crate::hosts`): a member's is the member's to update (`docs/remote.md` 6.7).

use gpui_kit::{AppContext as _, Context};

use crate::hosts::Hosts;
use crate::shell::Shared;

impl Shared {
    pub(super) fn replace_daemon(&mut self, cx: &mut Context<Self>) {
        let Some(own) = Hosts::global(cx).own_terminals().cloned() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let replaced = cx
                .background_spawn(async move { own.replace_daemon() })
                .await;
            if let Err(error) = &replaced {
                log::warn!("couldn't stop the other build's terminal daemon: {error}");
            }
            this.update(cx, |this, cx| {
                let own = (this.terminals.views.iter())
                    .filter(|(terminal, _)| terminal.host.is_this())
                    .map(|(_, made)| made);
                for made in own {
                    made.view.update(cx, |view, cx| match &replaced {
                        Ok(()) => view.try_again(cx),
                        Err(error) => view.replace_failed(error, cx),
                    });
                }
            })
            .ok();
        })
        .detach();
    }
}
