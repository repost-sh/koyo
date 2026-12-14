//! Service connections (`docs/remote.md` 5.3): bytes copied both ways between a caller on the
//! wire and a service's socket, or between a local client and a host on the wire, knowing
//! nothing of the service's protocol. Each way is one blocking read and one blocking write at
//! a time, so a side reads only as fast as the other side takes: backpressure carries end to
//! end, and the daemons' own limits measure the caller. An end that finishes sending closes
//! that way only; an end that breaks closes both.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use koyo_gateway_control::DeviceId;
use parking_lot::Mutex;

use crate::gateway::Gateway;

/// The bytes one read copies at most.
const CHUNK: usize = 64 * 1024;

/// A forward's two ends, or the app's calls passed on (`proxy`), or a contents connection's one
/// (`contents`), held to close it from outside.
pub struct Ends {
    wire: TcpStream,
    local: Option<UnixStream>,
}

impl Ends {
    pub fn of(wire: &TcpStream, local: &UnixStream) -> io::Result<Ends> {
        Ok(Ends {
            wire: wire.try_clone()?,
            local: Some(local.try_clone()?),
        })
    }

    /// A contents connection's.
    pub fn wire(wire: &TcpStream) -> io::Result<Ends> {
        Ok(Ends {
            wire: wire.try_clone()?,
            local: None,
        })
    }

    /// Closes both ends, each way.
    pub fn close(&self) {
        let _ = self.wire.shutdown(Shutdown::Both);
        if let Some(local) = &self.local {
            let _ = local.shutdown(Shutdown::Both);
        }
    }
}

/// The forwards running, and the contents connections served, by the device on their far side:
/// what that device's removal, or its silence, closes.
#[derive(Default)]
pub struct Forwards {
    running: Mutex<HashMap<DeviceId, HashMap<u64, Arc<Ends>>>>,
    next: AtomicU64,
}

impl Forwards {
    pub fn insert(&self, device: DeviceId, ends: Arc<Ends>) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.running
            .lock()
            .entry(device)
            .or_default()
            .insert(id, ends);
        id
    }

    pub fn forget(&self, device: &DeviceId, id: u64) {
        let mut running = self.running.lock();
        if let Some(forwards) = running.get_mut(device) {
            forwards.remove(&id);
            if forwards.is_empty() {
                running.remove(device);
            }
        }
    }

    /// Closes every forward of `device`.
    pub fn close(&self, device: &DeviceId) {
        let closing = self.running.lock().remove(device);
        for ends in closing.into_iter().flat_map(HashMap::into_values) {
            ends.close();
        }
    }
}

/// Copies between `wire`, whose far side is `device`, and `local` until both ways end.
pub fn pipe(gateway: &Arc<Gateway>, device: DeviceId, wire: &TcpStream, local: &UnixStream) {
    let ends = match Ends::of(wire, local) {
        Ok(ends) => Arc::new(ends),
        Err(error) => {
            log::warn!("couldn't forward for {device}: {error}");
            return;
        }
    };
    let Some(id) = gateway.enlist_forward(device, Arc::clone(&ends)) else {
        return;
    };
    let close_both = || ends.close();
    std::thread::scope(|scope| {
        let upstream = std::thread::Builder::new()
            .name("gateway-forward".into())
            .spawn_scoped(scope, || {
                copy(local, wire, || wire.shutdown(Shutdown::Write), close_both);
            });
        if let Err(error) = upstream {
            log::warn!("couldn't forward for {device}: {error}");
            close_both();
            return;
        }
        copy(wire, local, || local.shutdown(Shutdown::Write), close_both);
    });
    gateway.forwards.forget(&device, id);
}

/// Copies `from` to `to` until `from` ends, then `ended`; or until either breaks, then
/// `broke`.
fn copy(
    mut from: impl Read,
    mut to: impl Write,
    ended: impl FnOnce() -> io::Result<()>,
    broke: impl FnOnce(),
) {
    let mut chunk = vec![0u8; CHUNK];
    loop {
        match from.read(&mut chunk) {
            Ok(0) => {
                if ended().is_err() {
                    broke();
                }
                return;
            }
            Ok(len) => {
                if to.write_all(&chunk[..len]).is_err() {
                    broke();
                    return;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => {
                broke();
                return;
            }
        }
    }
}
