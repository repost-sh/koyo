//! A Mac host updated when a member of its pool asks (`docs/remote.md` 7.6): the app's own
//! updater, run in its gateway's process, which is this executable's (`koyo gateway`), with no
//! window and nothing opened after. It reads the feed as the app does; a newer release is
//! downloaded, checked and copied beside the bundle (`install`), put in place of it
//! (`hand_over`), and the daemons whose jobs are registered restart into it, the gateway last,
//! once the member that asked heard it's updated: its restart ends this process. While Koyo is
//! open on that Mac it's the app's to update there. A restart of the terminal daemon ends every
//! terminal, and one of the agent host the chats at work, so it holds while either runs, naming
//! them, unless the member says to go ahead.

use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;

use koyo_app_control::Endpoint;
use koyo_gateway_control::update::{Outcome, Request, Step};
use koyo_host::daemons::All;
use koyo_host::fetch::Curl;
use koyo_host::update::{InGateway, hold, restart_from_gateway};
use koyo_host::{Report, Updater};

use super::feed::{self, Answer};
use super::hand_over::put_in_place;
use super::install::{self, Halt, Progress, Work};
use super::installed::{self, Installed};
use super::staged::Staged;
use super::words::{sentence, unreleased, why};
use crate::blocking::{self, Blocking};

/// The release this Koyo is.
const RELEASE: &str = env!("CARGO_PKG_VERSION");

/// What a Mac host says while Koyo is open there.
pub const OPEN: &str = "Koyo is open on that Mac. Update it there.";

/// The app's updater, for its gateway to update this Mac with.
pub struct MacHost;

impl Updater for MacHost {
    fn start(&self, request: Request, mut report: Report) {
        let started = blocking::thread("koyo-update", move |may| {
            let finished = match koyo_daemon::data_dir() {
                Some(data) => update(&request, &data, &mut |step| report.step(step), may),
                None => Outcome::Failed(
                    "Koyo can't tell where its data folder is: there's no home folder.".to_owned(),
                )
                .into(),
            };
            finished.tell(report, may);
        });
        if let Err(error) = started {
            log::error!("updates: the update didn't start: {error}");
        }
    }
}

/// Updates this Mac, whose Koyo keeps its data in `data`, as `request` asks, telling `told` each
/// step: how it ended, and once updated the gateway's own job, which restarts after that.
fn update(
    request: &Request,
    data: &Path,
    told: &mut dyn FnMut(Step),
    may: Blocking<'_>,
) -> InGateway {
    if open(data, may) {
        return Outcome::Failed(OPEN.to_owned()).into();
    }
    let installed = match installed::find(may) {
        Ok(installed) => installed,
        Err(why) => return Outcome::Failed(unreleased(&why).said().to_string()).into(),
    };
    let release = match feed::look(&Curl, &installed.feed, installed.macos, may) {
        Ok(Answer::Newer(release)) => release,
        Ok(Answer::Current) => return Outcome::Current.into(),
        Ok(Answer::NeedsMacos(release)) => {
            return Outcome::Failed(format!(
                "Koyo {} needs macOS {} or later; that Mac has {}.",
                release.version,
                release.minimum_macos.as_macos(),
                installed.macos.as_macos()
            ))
            .into();
        }
        Err(why) => {
            return Outcome::Failed(sentence(&format!("Couldn't check for updates: {why}"))).into();
        }
    };
    let (daemons, manager) = match All::of_this_user(may) {
        Ok(found) => found,
        Err(why) => return Outcome::Failed(why).into(),
    };
    let holds = || hold(&daemons, &manager, RELEASE, request.end_terminals, may);
    if let Err(held) = holds() {
        return held.into();
    }
    let staged = match stage(&installed, release, told, may) {
        Ok(staged) => staged,
        Err(failed) => return failed.into(),
    };
    if let Err(held) = holds() {
        staged.discard(may);
        return held.into();
    }
    told(Step::Installing);
    if let Err(why) = put_in_place(staged, &installed.bundle, &installed.trust, may) {
        return Outcome::Failed(sentence(&format!("Koyo wasn't put in place: {why}"))).into();
    }
    told(Step::Installed);
    match restart_from_gateway(&daemons, &manager, told, may) {
        Ok(then) => InGateway {
            outcome: Outcome::Updated,
            then,
        },
        Err(why) => Outcome::Failed(why).into(),
    }
}

/// Whether a Koyo of the data folder `data` is open: its control socket answers, as every
/// running Koyo serves its folder's (`control::start`).
fn open(data: &Path, _: Blocking<'_>) -> bool {
    Endpoint::for_data_dir(data).is_ok_and(|endpoint| koyo_daemon::connect(endpoint.path()).is_ok())
}

/// The release `release` downloaded, checked and copied beside the bundle `installed` runs
/// from, as the app stages one, telling `told` how far it is.
fn stage(
    installed: &Installed,
    release: feed::Release,
    told: &mut dyn FnMut(Step),
    may: Blocking<'_>,
) -> Result<Staged, Outcome> {
    let of = release.bytes;
    told(Step::Downloading { received: 0, of });
    let work = Work {
        image: installed.feed.image(release.version),
        release,
        bundle: installed.bundle.clone(),
        trust: installed.trust.clone(),
        macos: installed.macos,
        fetch: Arc::new(Curl),
    };
    let told = RefCell::new(told);
    let said = |progress: Progress| match progress {
        Progress::Received(received) => (told.borrow_mut())(Step::Downloading { received, of }),
        Progress::Preparing => (told.borrow_mut())(Step::Checking),
        Progress::Done(_) => {}
    };
    let (_going, stop) = std::sync::mpsc::channel();
    match install::run(&work, &said, &stop, may) {
        Ok(staged) => Ok(staged),
        Err(Halt::Failed(failure)) => Err(Outcome::Failed(why(&failure))),
        Err(Halt::Stopped) => Err(Outcome::Failed("The update was stopped.".to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use koyo_app_control::Endpoint;
    use koyo_gateway_control::update::{Outcome, Request};

    use super::{OPEN, update};
    use crate::blocking::in_test;

    #[test]
    fn a_mac_where_koyo_is_open_is_updated_there_and_not_by_another_device() {
        let data = Path::new(env!("KOYO_TARGET_DIR")).join(format!("uh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let request = Request {
            version: "0.2.0".parse().unwrap(),
            artifacts: Vec::new(),
            end_terminals: true,
        };
        let asked = || in_test(|may| update(&request, &data, &mut |_| {}, may).outcome);
        let closed = asked();
        assert_ne!(closed, Outcome::Failed(OPEN.to_owned()), "{closed:?}");
        let endpoint = Endpoint::for_data_dir_in(&data, &data).unwrap();
        assert!(endpoint.path().starts_with(&data));
        std::fs::create_dir_all(endpoint.path().parent().unwrap()).unwrap();
        let open = koyo_daemon::bind(endpoint.path()).unwrap();
        assert_eq!(asked(), Outcome::Failed(OPEN.to_owned()));
        drop(open);
        std::fs::remove_dir_all(&data).unwrap();
    }
}
