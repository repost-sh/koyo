//! On a Mac, the jobs loaded over SSH with nobody at the screen, which the app at the screen
//! takes over (`docs/remote.md` 7.4), as remote access answers the app: the terminals running
//! here outlive the move.
#![cfg(target_os = "macos")]

use koyo_host::blocking::Blocking;

use super::Host;
use super::terminals::{open, running};

#[test]
fn at_the_screen_the_jobs_loaded_over_ssh_are_taken_over_and_the_terminals_outlive_them() {
    let alpha = Host::new("alpha");
    let lent = Blocking::lent;
    alpha.manager.at_the_screen(false);
    alpha.said(&["on"]);
    assert_eq!(alpha.access().take_over(lent()), Ok(false));
    let over_ssh = alpha.manager.ran();
    let bootstraps = |ran: &[String], domain: &str| {
        let into = format!("bootstrap {domain} ");
        ran.iter()
            .filter(|command| command.starts_with(&into))
            .count()
    };
    assert_eq!(bootstraps(&over_ssh, "user/501"), 4);
    assert_eq!(bootstraps(&over_ssh, "gui/501"), 0);

    alpha.manager.at_the_screen(true);
    let terminals = alpha.daemons.terminals();
    let build = open(&terminals, &alpha.home());
    assert_eq!(alpha.access().take_over(lent()), Ok(true));
    let moved = alpha.manager.ran();
    assert_eq!(bootstraps(&moved, "gui/501"), 4, "{moved:?}");
    assert_eq!(running(&terminals), [build], "the terminal outlived the move");
    assert_eq!(alpha.registered(), 4);
    assert_eq!(alpha.access().take_over(lent()), Ok(false));
    assert_eq!(alpha.said(&["on"]), format!("On at {}.\n", alpha.address()));
}
