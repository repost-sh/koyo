//! Where a data folder's containers are, as the daemons that reach them are told it: the
//! terminal daemon, which runs a container's terminals and a chat's CLI there, and the agent
//! host, which runs a chat's harness there, each through `koyo container exec`, which they tell
//! it in turn. Each is given the [`Site`]'s words, as the workspace service is given `--incus`
//! (`Daemon::workspace_of`): a server's own on a server, a test's stand-in Incus and folders in
//! a test. The agent host's come after its program (`koyo_agent::client::host_command`).

use std::io;

use koyo_place::Site;

use super::text;

/// The words that tell a daemon `site`, each written into its job, which holds text alone.
pub(super) fn words(site: &Site) -> io::Result<Vec<String>> {
    text(site.incus.as_os_str())?;
    Ok(site.words())
}
