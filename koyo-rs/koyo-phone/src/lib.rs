//! The phone's core: what an iPhone does to be one of the person's devices, in Rust, for the app
//! to link as a static library. It speaks to each host's gateway itself, over TLS from its own
//! key (`koyo_rpc::tls`), `koyo.pool.v1` and every service's package on one connection per host:
//! a phone runs no gateway of its own.
//!
//! A [`Phone`] is given its key's 32-byte seed, which the system's key store keeps, and a folder
//! of its own, where it keeps the last pool it read to know where to connect. It joins a pool by
//! proving a code, scanned or typed, to the host that showed it, by SPAKE2 bound to the TLS
//! session (`joining`), and then keeps one connection to every host of the pool it can reach,
//! pinned to the host's key: it takes the pool as it changes on it, and dials a host it lost
//! again, waiting longer each time it can't reach it (`host`); a host whose address another key
//! answers at was set up again, and it says so. A code from inside a pool joins the code's, in
//! place of the one held. Through any host it is connected to it removes a device; it leaves with
//! or without one to tell. Removed, as a host's pool says or as a host refuses its key, or having
//! left, it forgets its pool and says so.
//!
//! Through each host it asks something of, it reaches that host's services itself: the
//! workspace service for its projects and the worktrees of each, which it groups with every
//! other host's into one list of the pool's projects, as the window does (`projects`); the agent
//! host for its chats, each thread opened handed on with its rows as it changes; and the
//! terminal daemon for its terminals, each attached one's screen handed on packed (`packed`)
//! when it changes. A service that lacks a call the phone makes stands behind while the host's
//! others work.
//! Through a host's workspace service it makes a worktree of a project there or in Cloud, as the
//! Mac's New Worktree does (`worktrees`), and deletes one, as its Delete does (`deleting`), each
//! in the Mac's own words, and follows what a worktree's checkout changed and how its branch stands
//! (`checkouts`). Through each Mac's app it follows every worktree's tabs and their panes once
//! the Mac's home is followed, and hands each worktree of the pool its layout with the home
//! (`layouts`); it follows the Mac's branch prefix and look (`macs`), and splits, closes, brings
//! back and moves panes and tabs there (`panes`), as the person on the phone does; with no Mac's
//! app ever heard, a worktree's sessions stand alone. Through a Mac's app it follows the spaces of its
//! sidebar too, so the phone lists the projects as that Mac does (`spaces`). Of all that it makes
//! the home, one tree from the Mac's spaces down to each session of each worktree, of what each
//! host answered last, kept until it answers again and in the phone's folder, and hands it on once
//! it took something of every host, and again as it changes (`home`).
//!
//! What it hands the app, [`Update`], what the app asks, [`Request`], and what it answers,
//! [`Answer`] or [`PhoneError`], are plain data that serialize; the C boundary the app links,
//! `include/koyo_phone.h` (`ffi`), carries them as JSON, and a screen as its packed bytes.
//!
//! Threads throughout, each call waited for on gRPC's runtime.

mod answered;
mod chats;
mod checkouts;
mod deleting;
mod error;
mod feed;
pub mod ffi;
#[cfg(test)]
mod fixtures;
mod follows;
mod home;
mod host;
mod info;
mod joining;
mod layouts;
mod lists;
mod macs;
pub mod packed;
mod panes;
mod phone;
mod projects;
mod request;
mod said;
mod saved;
mod services;
mod shared;
mod spaces;
mod state;
mod terminals;
mod themes;
mod update;
mod worktrees;

pub use chats::FileToSend;
pub use chats::queue::QueueAct;
pub use checkouts::{Checkout, Next, NextKind, PullRequest};
pub use deleting::{BranchNote, Deleting, Said};
pub use error::PhoneError;
pub use home::{
    Home, HomeHost, HomeProject, HomeRow, HomeSession, HomeSpace, HomeTab, HomeWorktree, TabShape,
    ToGroup,
};
pub use info::Info;
pub use layouts::{LaidPage, LaidTab, Layout, MoveTo};
pub use panes::{PaneAct, PaneWith};
pub use phone::{Config, HEARTBEAT, Phone};
pub use projects::{Project, Worktree};
pub use request::{Answer, Request};
pub use said::Words;
pub use services::{Service, ServiceState};
pub use state::{Device, DeviceState, State};
pub use terminals::Act;
pub use themes::{Acknowledgement, ThemeChoice};
pub use update::{
    ListedTerminal, ListedThread, PickedThemes, Scheme, Shown, Themed, ThreadView, Update,
};
pub use worktrees::{Base, Bases, NewWorktree, OfferedFile, Offered, On, Server};

/// The git commit this build of the phone's core was compiled from.
pub const COMMIT: &str = env!("KOYO_COMMIT");
