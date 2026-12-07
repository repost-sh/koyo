//! On a Mac, the jobs loaded over SSH with nobody at the screen, which the app at the screen
//! takes over (`docs/remote.md` 7.4), as remote access answers the app: refused while terminals
//! run that it would end.
#![cfg(target_os = "macos")]

use koyo_host::blocking::Blocking;
use koyo_host::remote::{Refused, Running};

use super::Host;
use super::terminals::{open, running};

#[test]
fn at_the_screen_the_jobs_loaded_over_ssh_are_taken_over_once_terminals_may_end() {
    let alpha = Host::new("alpha");
    let lent = Blocking::lent;
    alpha.manager.at_the_screen(false);
    alpha.said(&["on"]);
    assert_eq!(alpha.access().take_over(false, lent()), Ok(false));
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
    open(&terminals, "build", &alpha.home());
    assert_eq!(
        alpha.access().take_over(false, lent()),
        Err(Refused::TerminalsRun(vec![Running {
            name: "build".to_owned(),
            cwd: alpha.home(),
        }]))
    );
    let asked = alpha.manager.ran();
    assert!(
        asked.iter().all(|command| command.starts_with("print")),
        "nothing moved before the terminals may end: {asked:?}"
    );
    assert_eq!(running(&terminals), ["build"]);

    assert_eq!(alpha.access().take_over(true, lent()), Ok(true));
    let moved = alpha.manager.ran();
    assert_eq!(bootstraps(&moved, "gui/501"), 4, "{moved:?}");
    assert!(running(&terminals).is_empty());
    assert_eq!(alpha.registered(), 4);
    assert_eq!(alpha.access().take_over(false, lent()), Ok(false));
    assert_eq!(alpha.said(&["on"]), format!("On at {}.\n", alpha.address()));
}
