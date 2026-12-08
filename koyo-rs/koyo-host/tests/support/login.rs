//! A home whose login shell finds nothing of the machine's, as each gateway test's home is
//! (`koyo-gateway/tests/gateway`): `sh`'s login profile there sets the `PATH` to the home's own
//! `bin`, where a test puts the programs it means to be found, then `tools`, which holds `env`
//! alone, which the login shell prints its environment with. A gateway started on it with
//! `SHELL=/bin/sh` looks for the harnesses on that `PATH` (`docs/hosts.md` 5.2), so it finds
//! none of the person's, and runs none to ask its version.

use std::io;
use std::path::Path;

/// Makes `home` a home whose login shell's `PATH` is its own `bin`, then `tools`.
pub fn login_home(home: &Path) -> io::Result<()> {
    for dir in ["bin", "tools"] {
        std::fs::create_dir_all(home.join(dir))?;
    }
    let env = home.join("tools/env");
    if std::fs::symlink_metadata(&env).is_err() {
        std::os::unix::fs::symlink("/usr/bin/env", &env)?;
    }
    std::fs::write(
        home.join(".profile"),
        "PATH=\"$HOME/bin:$HOME/tools\"\nexport PATH\n",
    )
}
