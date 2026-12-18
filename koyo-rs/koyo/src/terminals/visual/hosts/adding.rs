//! Projects the second host holds, added there as a person adds one in the Koyo that runs on it:
//! through that host's own workspace service, as its folder picker does. Nothing in this Mac's
//! window adds a project on another host (`docs/hosts.md` H1); it lists what the host holds, as
//! the host says it changed.

use std::path::Path;

use super::super::drive::wait_until;
use super::host_named;
use super::loopback::{Folder, add_project};
use crate::place::{HostId, Seat};
use crate::visual::{Drawn, Result};

/// The project `root` is in, added on the second host, `two`, known here as `host`: once the
/// window lists it, with its checkouts there, its main checkout there selected. A picture of it,
/// saved as `picture`.
pub(super) fn held_there(
    drawn: &mut Drawn,
    (host, two): (HostId, &Folder),
    root: &Path,
    picture: &str,
    said: &mut Vec<String>,
) -> Result<Seat> {
    let name = drawn.cx.read(|cx| host_named(host, cx));
    let added = add_project(&two.data, root)?;
    let at = Seat {
        host,
        path: added.path,
    };
    let shell = drawn.shell.clone();
    let listed = |drawn: &mut Drawn| {
        drawn.cx.read(|cx| shell.read(cx).shared.read(cx).workspace.project_at(&at).is_some()) && drawn.select(&at, root)
    };
    wait_until(drawn, &format!("{name}'s project listed, with its checkouts"), |drawn| Ok(listed(drawn)))?;
    drawn.draw()?;
    said.push(format!("{}", drawn.save(picture)?.display()));
    said.push(format!(
        "{} added on {name} through its own workspace service, as a person there adds one, and listed here",
        added.name
    ));
    Ok(at)
}
