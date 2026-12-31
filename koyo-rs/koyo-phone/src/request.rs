//! What the app asks of the phone, and what it answers: plain data both ways, so a request
//! crosses a C boundary as JSON and its answer, or a [`PhoneError`], comes back as JSON.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use koyo_chat_api::ids::{ItemId, ThreadId};
use koyo_chat_api::kept::Rendition;
use koyo_chat_api::methods::{Catalog, RequestsRespond, RespondParams, UpdateParams};
use koyo_chat_api::model::{Attachment, Item, Thread};
use koyo_chat_api::verbosity::Preset;
use koyo_app_api::accounts::AccountPick;
use koyo_app_api::ops::shared::{Closed, PanePlace};
use koyo_pool_api::{DeviceId, JoinCode};
use koyo_term_api::{Handle, TerminalRecord};
use koyo_workspace_api::new_worktree::Preview;
use koyo_workspace_api::{Loss, Prefix, Start, WorktreeId};
use serde::{Deserialize, Serialize};

use crate::chats::queue::QueueAct;
use crate::chats::{self, FileToSend};
use crate::checkouts;
use crate::deleting::{self, Deleting};
use crate::error::PhoneError;
use crate::home;
use crate::host;
use crate::macs;
use crate::panes::{self, PaneAct};
use crate::projects::Worktree;
use crate::shared::Shared;
use crate::terminals::{self, Act};
use crate::themes::{self, Acknowledgement, ThemeChoice};
use crate::worktrees::{self, Bases, NewWorktree, OfferedFile, Server};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    /// Joins the pool of the host that showed `code`, as scanned or as a person types what the
    /// host writes ([`JoinCode::typed`]), from inside another pool too.
    Join { code: String },
    /// Removes `device` from the pool for good. This phone leaves, and is answered done
    /// whether or not a host could be told.
    Remove { device: DeviceId },
    /// Reaches every host again at once: the app is back in front, or the phone's network changed,
    /// so a connection may be gone without a word, and a host out of reach be back. A connection
    /// that still answers stays. Answered done, the state coming as each host is reached.
    Reconnect {},
    /// Follows what the home is made of on `host` (`home`), each part asked for again now and
    /// each time the host's connection is back: its projects and the worktrees of each, in one
    /// list with those of every other host followed (`docs/hosts.md` 6.6), its threads, its
    /// terminals, and of a Mac the spaces of its sidebar. Answered done once each answered, the
    /// home coming as `Update::Home` once it took something of every host, then again each time
    /// it changes; the first that failed, else.
    Home { host: DeviceId },
    /// Says the host the person picked on the home, or every host: the home is listed in its
    /// spaces from now on while it's a Mac that has any, else in those of the first Mac, in the
    /// order of their keys, that has any. Answered done.
    HomeHost {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host: Option<DeviceId>,
    },
    /// A new thread on `host`, working in `cwd`.
    CreateThread { host: DeviceId, cwd: String },
    /// Forks `thread` on `host` into a new branched conversation.
    ForkThread { host: DeviceId, thread: ThreadId },
    /// Follows `thread` on `host`: answered done once it's open, the thread coming as
    /// `Update::Thread` as it is now, then again each time it changes, and the text streaming
    /// into an item of it as `Update::ThreadAppended`.
    OpenThread { host: DeviceId, thread: ThreadId },
    /// Preloads `thread` on `host` into the local cache and hands it on as `Update::Thread`
    /// without keeping a live subscription stream open.
    WarmThread { host: DeviceId, thread: ThreadId },
    /// Reads the full item `item` of `thread` on `host` from the local replica cache when a
    /// collapsed work row is expanded.
    ChatItem {
        host: DeviceId,
        thread: ThreadId,
        item: ItemId,
    },
    /// What the agent `provider` on `host`, the host's first when `None`, offers a chat working
    /// in `cwd`, as the composer's chips offer it: its models, the efforts each thinks at, and
    /// the model and mode a chat that names none runs on and in.
    Catalog {
        host: DeviceId,
        cwd: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        provider: Option<String>,
    },
    /// Sets a thread on `host` to what `params` says, as the composer's chips do: what's left
    /// out stays as it is, and `null` goes back to what the agent's settings choose.
    UpdateThread { host: DeviceId, params: UpdateParams },
    /// Stops following `thread` on `host` here: it changes no more on this phone, and stays as
    /// it is everywhere.
    LeaveThread { host: DeviceId, thread: ThreadId },
    /// The person has seen `thread` on `host`, so what it has new isn't, on every device. When they
    /// come `back` to it, what was said since they last had is marked in its timeline.
    ReadThread {
        host: DeviceId,
        thread: ThreadId,
        back: bool,
    },
    /// Closes `thread` on `host` on every device, as closing its tab does: a chat no tab shows
    /// any more is stopped (D13).
    CloseThread { host: DeviceId, thread: ThreadId },
    /// Sends `text` to `thread` on `host`, with `files`: a turn of its own, or, while one is on,
    /// a message that waits in the queue after it and goes as its turn comes.
    Send {
        host: DeviceId,
        thread: ThreadId,
        text: String,
        files: Vec<FileToSend>,
    },
    /// Every picture of `thread` on `host`, however far back, in its timeline's order, as the host
    /// lists them.
    ThreadPictures { host: DeviceId, thread: ThreadId },
    /// Reads the file a chat on `host` names as `file`, what a message attached or a picture a tool
    /// gave back, as `rendition`, into `folder`, once: answered with where it is, asking no host
    /// when it's there already.
    ReadFile {
        host: DeviceId,
        file: String,
        rendition: Rendition,
        folder: PathBuf,
    },
    /// Reads the pictures a chat on `host` names as `files`, each at a tile's size, into `folder`,
    /// once: answered with where each is, asking the host in one go for those not there already.
    ReadThumbnails {
        host: DeviceId,
        files: Vec<String>,
        folder: PathBuf,
    },
    /// Stops `thread`'s turn on `host`, which holds what its queue has for a person.
    Stop { host: DeviceId, thread: ThreadId },
    /// Does `act` to the queue of `thread` on `host`, the messages that wait for a turn of their
    /// own: one sent now, changed or taken off, or all of them let go or taken off.
    Queue {
        host: DeviceId,
        thread: ThreadId,
        act: QueueAct,
    },
    /// Lays every thread out at the Mac's verbosity called `preset` from now on: how much of
    /// what an agent did along the way shows. Each thread open is handed on again as it shows
    /// then, `Update::Thread`; until it's asked, the Mac's own default.
    ChatVerbosity { preset: Preset },
    /// Answers what an agent on `host` asks.
    Respond {
        host: DeviceId,
        respond: RespondParams,
    },
    /// A new terminal in `worktree` on `host`, running the host's shell.
    OpenTerminal { host: DeviceId, worktree: PathBuf },
    /// Does `act` to `terminal` on `host`.
    Terminal {
        host: DeviceId,
        terminal: Handle,
        act: Act,
    },
    /// What new worktrees of `project`, the main checkout on `host`, start from, a new branch
    /// named under `prefix`, what the person set new branches to go under, and the folder `host`
    /// makes them in: New Worktree's first question.
    Branches {
        host: DeviceId,
        project: PathBuf,
        prefix: Prefix,
    },
    /// The pool's Linux servers, which New Worktree in Cloud makes one on, for a project whose
    /// main checkout is on `host`, each with why it can't take one now.
    Servers { host: DeviceId },
    /// What New Worktree says a worktree called `name` is made as, under its name, as it's typed:
    /// the branch it checks out as `start`, a new one from a base under the prefix `Branches`
    /// said, or a branch itself; and its folder in `folder`, the folder `Branches` said, for one
    /// made on the project's host, none in Cloud. Answered at once, asking no host;
    /// `Preview(None)` while `name` names nothing for a new branch.
    Preview {
        name: String,
        start: Start,
        folder: Option<PathBuf>,
    },
    /// The files git ignores in `project`, the main checkout on `host`, which a worktree made in
    /// Cloud takes along when ticked, each ticked at first or not.
    OfferedFiles { host: DeviceId, project: PathBuf },
    /// Makes the worktree `new` asks for: answered with it once it's made, the home showing it as
    /// its host's follow hears it; in Cloud each step of its container's making comes in the home
    /// too (`Update::Home`).
    CreateWorktree(NewWorktree),
    /// What deleting the worktree `worktree` of `project`, the main checkout on `host`, would
    /// lose and do, as `host` says it: Delete's first question.
    InspectWorktree {
        host: DeviceId,
        project: PathBuf,
        worktree: WorktreeId,
    },
    /// Deletes the worktree `worktree` of `project`, the main checkout on `host`, as long as that
    /// loses no more than `loss`, what `InspectWorktree` said, and its branch with it when
    /// `delete_branch`. The pool's list then shows the project's worktrees as `host` lists them.
    DeleteWorktree {
        host: DeviceId,
        project: PathBuf,
        worktree: WorktreeId,
        loss: Loss,
        delete_branch: bool,
    },
    /// Does `act` to the layout of the Mac `host`, a layout's `mac`, as the phone's person does:
    /// the Mac's window stays where it is, and the Mac asks no one.
    Pane { host: DeviceId, act: PaneAct },
    /// Follows what the checkout of the worktree `worktree`, by its id, current on `host`, as the
    /// pool's list has it, changed since its last commit, how its branch stands and its pull
    /// request: `Update::Checkout` as soon as the host reads them, then again each time they
    /// change, and with none while it can't be followed, until `LeaveCheckout`. While it's
    /// followed the host keeps asking the branch's remote and GitHub. Answered done.
    Checkout { host: DeviceId, worktree: WorktreeId },
    /// Lets go of the checkout of the worktree `worktree` on `host`, as what shows it leaves the
    /// screen.
    LeaveCheckout { host: DeviceId, worktree: WorktreeId },
    /// Follows what new branches go under on the Mac `host`, as its settings say:
    /// `Update::Settings` now and each time it changes, with none while its app can't be reached.
    /// Answered done.
    Settings { host: DeviceId },
    /// Follows the theme of the Mac `host`, in either appearance, which its terminals on the phone
    /// are drawn in: `Update::Look` now and each time its theme changes. Answered done.
    Look { host: DeviceId },
    /// Koyo's colour themes, every one a Mac can pick, from the phone's own catalogue:
    /// `Answer::Themes`.
    Themes {},
    /// Whose work the colour themes are, and under what licence: `Answer::Acknowledgements`.
    Acknowledgements {},
    /// Picks the theme `theme` names, by its id, on the Mac `host`, for the appearance it's a
    /// theme of: answered done once the Mac has it, which its look and settings then tell.
    PickTheme { host: DeviceId, theme: String },
    /// Follows the accounts of the Mac `host` and their usage: `Update::Accounts` now and each time
    /// one changes. Answered done.
    Accounts { host: DeviceId },
    /// Makes the account `pick` names the one its provider's chats run as, as the person picks it
    /// on the Mac `host`: a Claude account for every device of the pool. Answered done once it's
    /// taken, which `Update::Accounts` then says.
    PickAccount { host: DeviceId, pick: AccountPick },
    /// Says the appearance the phone shows, dark when `dark`, which the Macs' terminals are
    /// drawn in the theme of from now on. Answered done.
    Appearance { dark: bool },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Done,
    Thread(Box<Thread>),
    Catalog(Box<Catalog>),
    Terminal(Box<TerminalRecord>),
    Branches(Box<Bases>),
    Preview(Option<Preview>),
    Servers(Vec<Server>),
    OfferedFiles(Vec<OfferedFile>),
    /// The worktree made, and the host it's on.
    Created(Box<Worktree>),
    Inspected(Box<Deleting>),
    /// The worktree is gone; its branch stayed, for this reason, when it was to go and
    /// couldn't.
    Deleted { branch_kept: Option<String> },
    /// Where a pane of a Mac's layout is after a split, a reopen or a move.
    Pane(PanePlace),
    /// What a close of a pane or a tab of a Mac's layout took, which `PaneAct::Reopen` brings
    /// back.
    Closed(Closed),
    /// Text copied from a terminal's active selection, or `None` when nothing is selected.
    Text(Option<String>),
    /// The pictures of a chat.
    Pictures(Vec<Attachment>),
    /// Where the file of a chat was read to.
    File(PathBuf),
    /// Where each of a chat's pictures is at a tile's size, by its name.
    Thumbnails(HashMap<String, PathBuf>),
    /// The full item of an open or cached chat, read locally when expanding a collapsed work row.
    Item(Option<Box<Item>>),
    /// The colour themes a Mac can pick.
    Themes(Vec<ThemeChoice>),
    /// Whose work the colour themes are.
    Acknowledgements(Vec<Acknowledgement>),
}

/// Does what `request` asks, blocking until it's done.
pub fn handle(
    phone: &crate::Phone,
    shared: &Arc<Shared>,
    request: Request,
) -> Result<Answer, PhoneError> {
    match request {
        Request::Join { code } => {
            let code = JoinCode::typed(&code).map_err(PhoneError::Code)?;
            phone.join(&code).map(|()| Answer::Done)
        }
        Request::Remove { device } => phone.remove(device).map(|()| Answer::Done),
        Request::Reconnect {} => {
            host::reconnect(shared);
            Ok(Answer::Done)
        }
        Request::Home { host } => home::follow(shared, host).map(|()| Answer::Done),
        Request::HomeHost { host } => {
            home::pick(shared, host);
            Ok(Answer::Done)
        }
        pictures @ (Request::ThreadPictures { .. }
        | Request::ReadFile { .. }
        | Request::ReadThumbnails { .. }) => handle_pictures(shared, pictures),
        Request::OpenTerminal { host, worktree } => terminals::open(shared, host, worktree)
            .map(|terminal| Answer::Terminal(Box::new(terminal))),
        Request::Terminal {
            host,
            terminal,
            act,
        } => terminals::act(shared, host, &terminal, act),
        Request::Pane { host, act } => panes::act(shared, host, act),
        Request::Checkout { host, worktree } => {
            checkouts::follow(shared, host, worktree).map(|()| Answer::Done)
        }
        Request::LeaveCheckout { host, worktree } => {
            checkouts::leave(shared, host, worktree);
            Ok(Answer::Done)
        }
        Request::Settings { host } => macs::settings(shared, host).map(|()| Answer::Done),
        Request::Look { host } => macs::look(shared, host).map(|()| Answer::Done),
        Request::Themes {} => Ok(Answer::Themes(themes::choices())),
        Request::Acknowledgements {} => Ok(Answer::Acknowledgements(themes::acknowledgements())),
        Request::PickTheme { host, theme } => {
            themes::pick(shared, host, &theme).map(|()| Answer::Done)
        }
        Request::Accounts { host } => macs::accounts(shared, host).map(|()| Answer::Done),
        Request::PickAccount { host, pick } => {
            macs::pick_account(shared, host, pick).map(|()| Answer::Done)
        }
        Request::Appearance { dark } => {
            shared.terminals_open.take_appearance(dark);
            Ok(Answer::Done)
        }
        other => handle_chat(shared, other),
    }
}

/// Handles chat thread lifecycle, turns, queue, and prompt response requests.
fn handle_chat(shared: &Arc<Shared>, request: Request) -> Result<Answer, PhoneError> {
    match request {
        Request::CreateThread { host, cwd } => {
            chats::create(shared, host, cwd).map(|thread| Answer::Thread(Box::new(thread)))
        }
        Request::ForkThread { host, thread } => {
            chats::fork(shared, host, thread).map(|thread| Answer::Thread(Box::new(thread)))
        }
        Request::OpenThread { host, thread } => {
            chats::opening::open(shared, host, thread).map(|()| Answer::Done)
        }
        Request::WarmThread { host, thread } => {
            chats::warm(shared, host, thread).map(|()| Answer::Done)
        }
        Request::ChatItem { host, thread, item } => {
            Ok(Answer::Item(chats::item(shared, host, &thread, &item).map(Box::new)))
        }
        Request::Catalog {
            host,
            cwd,
            provider,
        } => chats::catalog(shared, host, cwd, provider)
            .map(|catalog| Answer::Catalog(Box::new(catalog))),
        Request::UpdateThread { host, params } => {
            chats::update(shared, host, &params).map(|thread| Answer::Thread(Box::new(thread)))
        }
        Request::LeaveThread { host, thread } => {
            chats::leave(shared, host, thread).map(|()| Answer::Done)
        }
        Request::ReadThread { host, thread, back } => {
            chats::read(shared, host, thread, back).map(|()| Answer::Done)
        }
        Request::CloseThread { host, thread } => {
            chats::close(shared, host, thread).map(|()| Answer::Done)
        }
        Request::Send {
            host,
            thread,
            text,
            files,
        } => chats::send(shared, host, thread, text, &files).map(|()| Answer::Done),
        Request::Stop { host, thread } => chats::stop(shared, host, thread).map(|()| Answer::Done),
        Request::Queue { host, thread, act } => {
            chats::queue::act(shared, host, thread, act).map(|()| Answer::Done)
        }
        Request::ChatVerbosity { preset } => {
            chats::verbosity(shared, preset);
            Ok(Answer::Done)
        }
        Request::Respond { host, respond } => {
            let services = shared.services(host)?;
            let answered = services.chats.request::<RequestsRespond>(&respond);
            shared.answer(host, answered).map(|_| Answer::Done)
        }
        worktree => handle_worktree(shared, worktree),
    }
}

/// Lists a chat's pictures, or reads some.
fn handle_pictures(shared: &Arc<Shared>, request: Request) -> Result<Answer, PhoneError> {
    match request {
        Request::ThreadPictures { host, thread } => {
            chats::pictures(shared, host, thread).map(Answer::Pictures)
        }
        Request::ReadFile {
            host,
            file,
            rendition,
            folder,
        } => chats::read_file(shared, host, &file, rendition, &folder).map(Answer::File),
        Request::ReadThumbnails {
            host,
            files,
            folder,
        } => chats::read_thumbnails(shared, host, files, &folder).map(Answer::Thumbnails),
        _ => Ok(Answer::Done),
    }
}

/// Handles worktree creation, inspection, and deletion requests.
fn handle_worktree(shared: &Arc<Shared>, request: Request) -> Result<Answer, PhoneError> {
    match request {
        Request::Branches {
            host,
            project,
            prefix,
        } => worktrees::branches(shared, host, &project, prefix)
            .map(|bases| Answer::Branches(Box::new(bases))),
        Request::Servers { host } => Ok(Answer::Servers(worktrees::servers(shared, host))),
        Request::Preview {
            name,
            start,
            folder,
        } => Ok(Answer::Preview(worktrees::preview(&name, &start, folder.as_deref()))),
        Request::OfferedFiles { host, project } => {
            worktrees::offered_files(shared, host, &project).map(Answer::OfferedFiles)
        }
        Request::CreateWorktree(new) => {
            worktrees::create(shared, new).map(|made| Answer::Created(Box::new(made)))
        }
        Request::InspectWorktree {
            host,
            project,
            worktree,
        } => deleting::inspect(shared, host, &project, &worktree)
            .map(|deleting| Answer::Inspected(Box::new(deleting))),
        Request::DeleteWorktree {
            host,
            project,
            worktree,
            loss,
            delete_branch,
        } => deleting::delete(shared, (host, &project), &worktree, loss, delete_branch)
            .map(|branch_kept| Answer::Deleted { branch_kept }),
        _ => Ok(Answer::Done),
    }
}
