//! A terminal whose program outlived the daemon before, taken back from its holder as the daemon
//! starts (`DESIGN` 9.2): its screen restored at the offset the kept screen shows it at, when this
//! build's engine kept it and the holder still has the output from there; else an empty screen
//! fed all the holder kept, and the program asked to draw itself again by a size it doesn't
//! keep. A holder whose program ended while no daemon ran gives its end, which is taken as any.

use std::sync::Arc;

use koyo_term_control::{Actor, ErrorCode, ProtocolError, Size, Status, TerminalRecord};
use koyo_term_engine::Engine;

use super::spawning::run;
use super::{Live, RING_BYTES, Ring, SCROLLBACK_BYTES, Session, engine_size, persist};
use crate::holder::manager::{self, Connected};
use crate::server::Daemon;

/// Takes back each terminal of `daemon`'s registry whose program its holder still keeps, as the
/// daemon starts; one whose holder doesn't answer stays ended, as the registry says.
pub fn take_back_all(daemon: &Arc<Daemon>) {
    let ended: Vec<TerminalRecord> = (daemon.registry.lock().iter())
        .filter(|record| record.exit.is_some_and(|exit| exit.daemon_restart))
        .cloned()
        .collect();
    for record in ended {
        let socket = manager::socket(&daemon.dir.terminal(&record.handle), record.incarnation);
        if !socket.exists() {
            continue;
        }
        let handle = record.handle.clone();
        let connected = match manager::connect(&socket) {
            Ok(connected) => connected,
            Err(error) if error.kind() == std::io::ErrorKind::ConnectionRefused => {
                log::info!("{handle}: its holder is gone");
                let _ = std::fs::remove_file(&socket);
                continue;
            }
            Err(error) => {
                log::warn!("{handle}: couldn't take its program back from its holder: {error}");
                continue;
            }
        };
        match take_back(daemon, record, connected) {
            Ok(_) => log::info!("{handle}: took its program back from its holder"),
            Err(error) => log::warn!("{handle}: couldn't take its program back: {}", error.message),
        }
    }
}

/// Takes `record`'s program back from its holder, `connected`, in a session of its own.
fn take_back(
    daemon: &Arc<Daemon>,
    record: TerminalRecord,
    connected: Connected,
) -> Result<TerminalRecord, ProtocolError> {
    let starting = daemon.starting()?;
    let handle = record.handle.clone();
    run(starting, &handle, move |daemon, live| {
        Session::taken(daemon, record, live, connected)
    })
}

impl Session {
    /// `record`'s session, its program held by the holder `connected`.
    fn taken(
        daemon: Arc<Daemon>,
        record: TerminalRecord,
        live: Arc<Live>,
        connected: Connected,
    ) -> Result<Session, ProtocolError> {
        let size = engine_size(record.size);
        let hello = connected.hello;
        let kept = persist::load(&persist::path(&daemon.dir.terminal(&record.handle)))
            .filter(|(_, offset)| (hello.begins..=hello.ends).contains(offset));
        let redraw = kept.is_none();
        let (engine, from) = if let Some((mut engine, offset)) = kept {
            engine.resize(size).map_err(|error| untaken(&error.to_string()))?;
            (engine, offset)
        } else {
            let engine = Engine::new(size, SCROLLBACK_BYTES)
                .map_err(|error| untaken(&error.to_string()))?;
            (engine, hello.begins)
        };
        let linked = connected.attach(from).map_err(|error| untaken(&error.to_string()))?;
        let mut session = Session::blank(daemon, record, live, engine, Ring::from(RING_BYTES, from));
        session.hold(linked)?;
        session.set_status(Status::Running, "taken back from its holder");
        session.publish(true);
        let action = "took the program back after the terminal daemon started again".to_owned();
        session.log(&Actor::system(), "take back".into(), action, Ok(()));
        if redraw {
            session.redraw();
        }
        Ok(session)
    }

    /// Has a full-screen program draw itself again: its terminal a row smaller, then its size.
    fn redraw(&self) {
        let Some(link) = &self.pty else { return };
        let size = self.record.size;
        let smaller = Size {
            rows: size.rows.saturating_sub(1).max(1),
            ..size
        };
        let _ = link.resize(smaller);
        let _ = link.resize(size);
    }
}

fn untaken(why: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::Internal, format!("couldn't take the program back: {why}"))
}
