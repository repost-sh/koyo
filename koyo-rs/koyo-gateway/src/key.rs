//! The device's key (`docs/remote.md` 4): an Ed25519 signing key made on the gateway's first
//! start, kept as PKCS#8 in its folder, readable by its user alone.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;

use koyo_gateway_control::KeyPair;
use ring::rand::SystemRandom;
use ring::signature::Ed25519KeyPair;

/// The key at `path`, or a new one written there; and whether it is new.
pub fn load_or_make(path: &Path) -> io::Result<(KeyPair, bool)> {
    let (pkcs8, made) = match fs::read(path) {
        Ok(pkcs8) => (pkcs8, false),
        Err(error) if error.kind() == ErrorKind::NotFound => (make(path)?, true),
        Err(error) => return Err(error),
    };
    let key = KeyPair::from_pkcs8(&pkcs8).map_err(|error| {
        io::Error::new(
            ErrorKind::InvalidData,
            format!("{} isn't a device key: {error}", path.display()),
        )
    })?;
    Ok((key, made))
}

/// Writes a new key to `path`, which mustn't exist, mode 0600; returns it.
fn make(path: &Path) -> io::Result<Vec<u8>> {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map_err(|error| io::Error::other(format!("couldn't make a device key: {error}")))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(pkcs8.as_ref())?;
    file.sync_all()?;
    Ok(pkcs8.as_ref().to_vec())
}
