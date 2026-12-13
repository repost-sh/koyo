//! An instance's unix `proxy` devices, served as Incus serves them while their instance runs: a
//! listener where a device's `listen` says, of its `mode`, and for each connection there one to
//! where its `connect` says, the bytes copied each way until either end goes. Incus listens in the
//! instance (`bind: container`) and connects on the host; with [`Standin::here`], whose
//! instances' paths are this machine's, both are this machine's paths.

use std::io;
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use super::Standin;
use crate::{Config, Devices};

/// The proxies a stand-in serves for one instance, until they're dropped, as its instance stops.
pub struct Proxies {
    served: Vec<Served>,
}

/// One device's listener: where it listens, and whether it's to stop.
struct Served {
    listen: PathBuf,
    stopped: Arc<AtomicBool>,
}

impl Standin {
    /// Serves the unix `proxy` devices among `devices`, an instance's, as Incus does while it
    /// runs: each listens at its `listen` path and joins every connection there to its `connect`
    /// path. A device of another type, or a proxy of another address than `unix:`, isn't one this
    /// stand-in serves, and is passed by.
    ///
    /// # Errors
    /// When a device's socket can't be made at its `listen` path.
    pub fn serve_proxies(&self, devices: &Devices) -> io::Result<Proxies> {
        let mut served = Vec::new();
        for device in devices.values() {
            let Some((listen, connect)) = unix_proxy(device) else {
                continue;
            };
            let listener = UnixListener::bind(&listen)?;
            if let Some(mode) = (device.get("mode")).and_then(|mode| u32::from_str_radix(mode, 8).ok()) {
                std::fs::set_permissions(&listen, std::fs::Permissions::from_mode(mode))?;
            }
            let stopped = Arc::new(AtomicBool::new(false));
            let stop = Arc::clone(&stopped);
            thread::Builder::new()
                .name("incus-standin-proxy".to_owned())
                .spawn(move || accept(&listener, &connect, &stop))?;
            served.push(Served { listen, stopped });
        }
        Ok(Proxies { served })
    }
}

/// The `listen` and `connect` paths of a unix proxy device.
fn unix_proxy(device: &Config) -> Option<(PathBuf, PathBuf)> {
    let path = |key: &str| device.get(key)?.strip_prefix("unix:").map(PathBuf::from);
    if device.get("type").map(String::as_str) != Some("proxy") {
        return None;
    }
    Some((path("listen")?, path("connect")?))
}

fn accept(listener: &UnixListener, connect: &Path, stopped: &AtomicBool) {
    for stream in listener.incoming() {
        if stopped.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = stream else { continue };
        let connect = connect.to_owned();
        let _ = thread::Builder::new()
            .name("incus-standin-proxied".to_owned())
            .spawn(move || join(stream, &connect));
    }
}

/// Joins `near`, a connection to the device, to its `connect` path: one that finds nothing there
/// is closed, as Incus closes it.
fn join(near: UnixStream, connect: &Path) {
    let Ok(far) = UnixStream::connect(connect) else {
        let _ = near.shutdown(Shutdown::Both);
        return;
    };
    let (Ok(mut near_reader), Ok(mut far_writer)) = (near.try_clone(), far.try_clone()) else {
        return;
    };
    let copying = thread::spawn(move || {
        let _ = io::copy(&mut near_reader, &mut far_writer);
        let _ = far_writer.shutdown(Shutdown::Both);
    });
    let (mut far_reader, mut near_writer) = (far, near);
    let _ = io::copy(&mut far_reader, &mut near_writer);
    let _ = near_writer.shutdown(Shutdown::Both);
    let _ = copying.join();
}

impl Drop for Proxies {
    /// Stops listening, as Incus does once the instance stops, and takes each socket away.
    fn drop(&mut self) {
        for served in &self.served {
            served.stopped.store(true, Ordering::SeqCst);
            let _ = UnixStream::connect(&served.listen);
            let _ = std::fs::remove_file(&served.listen);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};

    use super::*;

    #[test]
    fn a_unix_proxy_joins_its_listen_path_to_its_connect_path_until_it_stops() {
        let standin = Standin::here("standin-proxy").unwrap();
        let folder = standin.socket.parent().unwrap().to_owned();
        let (listen, connect) = (folder.join("door.sock"), folder.join("host.sock"));
        let host = UnixListener::bind(&connect).unwrap();
        let door = Config::from([
            ("type".to_owned(), "proxy".to_owned()),
            ("bind".to_owned(), "container".to_owned()),
            ("listen".to_owned(), format!("unix:{}", listen.display())),
            ("connect".to_owned(), format!("unix:{}", connect.display())),
            ("mode".to_owned(), "0660".to_owned()),
        ]);
        let disk = Config::from([("type".to_owned(), "disk".to_owned())]);
        let devices = Devices::from([("door".to_owned(), door), ("disk".to_owned(), disk)]);
        let proxies = standin.serve_proxies(&devices).unwrap();
        let mode = std::fs::metadata(&listen).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o660);

        let mut inside = UnixStream::connect(&listen).unwrap();
        inside.write_all(b"hello").unwrap();
        let (mut outside, _) = host.accept().unwrap();
        let mut heard = [0; 5];
        outside.read_exact(&mut heard).unwrap();
        assert_eq!(&heard, b"hello");
        outside.write_all(b"back").unwrap();
        drop(outside);
        let mut back = String::new();
        inside.read_to_string(&mut back).unwrap();
        assert_eq!(back, "back", "the far end going ends the near one");

        drop(proxies);
        assert!(UnixStream::connect(&listen).is_err(), "nothing listens once it stopped");
    }
}
