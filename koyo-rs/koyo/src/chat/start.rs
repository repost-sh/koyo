//! Starting a chat in a checkout, as app control starts one and Set Up Environment does
//! (`docs/cloud.md` 4.2): the host's catalog for it is asked first, without the folder's
//! commands, so nothing starts in the folder; what it runs with is chosen from that catalog; then
//! the host makes it, briefed when it's made for a task of Koyo's. What it's told first, and
//! where it's shown, is the caller's.

use std::path::Path;

use gpui_kit::{AsyncApp, Entity};
use koyo_agent::client::ClientError;
use koyo_agent::protocol::methods::{Catalog, CreateParams};
use koyo_agent::protocol::model::{Brief, Thread};

use super::Chats;
use super::chosen::Settings;

/// Why a chat wasn't started.
#[derive(Debug)]
pub(crate) enum Unstarted<E> {
    /// The host couldn't say what its chats in the checkout can run with.
    Catalog(ClientError),
    /// What it was to run with can't be, as the caller's choice says.
    Chosen(E),
    /// The host didn't make it.
    Made(ClientError),
}

/// Starts a chat on `provider` in the checkout at `cwd` of the host whose chats are `chats`: it
/// runs with what `choose` makes of the host's catalog there, and is briefed on `brief`. Done
/// with the chat made and that catalog.
pub(crate) async fn start<E>(
    chats: &Entity<Chats>,
    (provider, cwd): (&str, &Path),
    choose: impl FnOnce(&Catalog) -> Result<Settings, E>,
    brief: Option<Brief>,
    cx: &mut AsyncApp,
) -> Result<(Thread, Catalog), Unstarted<E>> {
    let asking = cx.update(|cx| chats.update(cx, |chats, cx| chats.ask_catalog(provider, cwd, cx)));
    let catalog = asking.await.map_err(Unstarted::Catalog)?;
    let chosen = choose(&catalog).map_err(Unstarted::Chosen)?;
    let params = CreateParams {
        brief,
        ..chosen.to_create(cwd)
    };
    let made = cx.update(|cx| chats.update(cx, |chats, cx| chats.create(params, cx)));
    let thread = made.await.map_err(Unstarted::Made)?;
    Ok((thread, catalog))
}
