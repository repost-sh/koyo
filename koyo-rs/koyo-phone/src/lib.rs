//! The phone's core (`docs/remote.md` 4, 5.3, 11): what an iPhone does to be one of the person's
//! devices, in Rust, for the app to link as a static library. It speaks the gateway's wire
//! (`koyo_gateway_wire`) to each host itself: a phone runs no gateway of its own.
//!
//! A [`Phone`] is given its key's 32-byte seed, which the system's key store keeps, and a folder
//! of its own, where it keeps the last pool it read to know where to connect. It joins a pool by
//! presenting a code, scanned or typed, to the host that showed it, and then keeps one control connection
//! to every host of the pool it can reach: it beats on each, takes the pool as it changes, and
//! calls a host it lost again, waiting longer each time it can't reach it; a host whose address
//! another key answers at was set up again, and it says so. A code from inside a pool joins the
//! code's, in place of the one held. Through any host it is connected to it removes a device; it
//! leaves with or without one to tell; to any host it opens a service connection, the byte
//! stream a service's protocol then runs on. Removed, or having left, it forgets its pool and
//! says so.
//!
//! Through each host it asks something of, it reaches that host's services itself: the
//! workspace service for its projects and the worktrees of each, which it groups with every
//! other host's into one list of the pool's projects, as the window does (`projects`); the agent
//! host for its chats, each thread opened handed on with its rows as it changes; and the
//! terminal daemon for its terminals, each attached one's screen handed on packed (`packed`)
//! when it changes. A service of another protocol stands behind while the host's others work.
//! Through a host's workspace service it makes a worktree of a project there or in Cloud, as the
//! Mac's New Worktree does (`worktrees`), and deletes one, as its Delete does (`deleting`), each
//! in the Mac's own words. Through a Mac's app it follows a worktree's layout, the Mac's tabs and
//! their panes, and the Mac's branch prefix and look (`macs`), and splits, closes, brings back
//! and moves panes and tabs there (`panes`), as the person on the phone does; with no Mac's app
//! to reach, a worktree's sessions stand alone.
//!
//! What it hands the app, [`Update`], what the app asks, [`Request`], and what it answers,
//! [`Answer`] or [`PhoneError`], are plain data that serialize; the C boundary the app links,
//! `include/koyo_phone.h` (`ffi`), carries them as JSON, and a screen as its packed bytes.
//!
//! Threads and blocking sockets throughout, as the gateway.

mod calls;
mod chats;
mod deleting;
mod error;
mod feed;
pub mod ffi;
mod links;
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
mod state;
mod terminals;
mod update;
mod worktrees;

pub use chats::FileToSend;
pub use deleting::{BranchNote, Deleting, Said};
pub use error::PhoneError;
pub use macs::Layout;
pub use panes::{PaneAct, PaneWith};
pub use phone::{Config, Phone};
pub use projects::{Project, Worktree};
pub use request::{Answer, Request};
pub use said::Words;
pub use services::ServiceState;
pub use state::{Device, DeviceState, State};
pub use terminals::Act;
pub use update::{Shown, ThreadView, Update};
pub use worktrees::{Base, Bases, NewWorktree, OfferedFile, Offered, On, Server};
