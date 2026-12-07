//! `koyo-host`: Koyo's program on a host with no app (`docs/remote.md` 7.1), which a Linux
//! install keeps as `koyo`. It runs the commands the app's executable runs with no window
//! (`koyo_host::Command`), the same way, as the release this workspace builds. On Linux its
//! gateway updates the install it is when a member asks; a Mac host is the app's.

use std::io::Write as _;
use std::process::ExitCode;

use koyo_host::Command;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(command) = args.next().as_deref().and_then(Command::named) else {
        let _ = writeln!(std::io::stderr(), "{}", koyo_host::usage());
        return ExitCode::FAILURE;
    };
    let release = env!("CARGO_PKG_VERSION");
    #[cfg(target_os = "linux")]
    let updater: Option<Box<dyn koyo_host::Updater>> =
        Some(Box::new(koyo_host::update::LinuxUpdater::new(release)));
    #[cfg(not(target_os = "linux"))]
    let updater = None;
    command.run(args, release, false, updater)
}
