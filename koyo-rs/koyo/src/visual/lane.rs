//! The lane check (`--visual-check-lane`): the app's own window, off screen, on the data folder
//! it's run with, where remote access is on and another host joined or will join, driven a step
//! at a time as a person would, each step a row of the remote access QA matrix
//! (`.artifacts/qa/2026-12-07-remote-access-qa-matrix.md`). It builds nothing and starts nothing
//! of its own: what runs is what the app runs when a person presses the same controls.
//!
//! ```sh
//! KOYO_DATA_DIR=<lane data> KOYO_CONFIG_DIR=<lane config> KOYO_LANE_PLAN=<plan.json> \
//!   KOYO_LANE_OUT=<folder> koyo --visual-check-lane
//! ```
//!
//! The plan (`plan::Plan`) names the other host, a repository and a folder in no repository on
//! it, and the steps, in order. For each step the check saves under `KOYO_LANE_OUT` a picture of
//! the window, `<step>.png`, and of a dialog open then, `<step>-dialog.png`, more where a step
//! has more to show, the words it relied on, `<step>.txt`, and `<step>.result`: `pass` or
//! `fail` and one line of why. It ends with the table of them, and exits non-zero when a step
//! failed.
//!
//! What only someone outside can do, the check asks for in `control/` under `KOYO_LANE_OUT`: it
//! writes `<wait>.waiting`, what it waits for and any value needed (a code it shows), and waits
//! for `<wait>.go`, as long as the plan's `outside`; a `.go` left from before is taken away
//! first. A step that waits once waits as `<step>`; one waiting on both ends of an outage as
//! `<step>-down` then `<step>-up`. RA-A-05 reads the address and the code to join with from
//! `control/RA-A-05.join`, as `koyo remote code` writes them.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{AnyWindowHandle, Modifiers, Pixels, Point, Subscription};

use super::{Drawn, Result};
use crate::modal;
use crate::remote_access::{Event, joining, remote_access};

mod places;
pub mod plan;

pub use plan::{Plan, Step};

/// What a step came to: `Ok` with why it passed, `Err` with why it failed.
pub type Ran = Result<String>;

/// A step of the check, as an area of the app takes it.
pub type Steps = fn(&str) -> Option<fn(&mut Lane, &Step) -> Ran>;

/// How long the app gets to write what's due once the last step is done, as it does quitting.
const LAST_WRITES: Duration = Duration::from_secs(2);

pub fn run(areas: &[Steps]) -> ExitCode {
    let ran = (|| {
        let mut lane = Lane::open()?;
        let steps = lane.plan.steps.clone();
        let results: Vec<(String, Ran)> = (steps.iter())
            .map(|step| (step.id.clone(), lane.take(step, areas)))
            .collect();
        lane.drawn.rest(LAST_WRITES);
        lane.drawn.draw()?;
        Ok(results)
    })();
    match ran {
        Ok(results) => {
            let failed = results.iter().any(|(_, ran)| ran.is_err());
            let mut table = vec!["| step | result | why |".to_owned(), "|---|---|---|".to_owned()];
            table.extend(results.into_iter().map(|(id, ran)| match ran {
                Ok(why) => format!("| {id} | pass | {why} |"),
                Err(why) => format!("| {id} | fail | {why} |"),
            }));
            let said = super::report(Ok(table));
            if said && !failed {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(why) => {
            super::report(Err(why));
            ExitCode::FAILURE
        }
    }
}

/// The run: the window, the plan, and where it says what it saw.
pub struct Lane {
    pub drawn: Drawn,
    pub plan: Plan,
    control: PathBuf,
    /// The step on now, and the words it relied on so far.
    step: String,
    seen: Vec<String>,
    /// What remote access said once, as notices, in the order it said them.
    notices: Rc<RefCell<Vec<String>>>,
    _notices: Subscription,
    /// What a step left for one after it.
    pub left: Left,
}

/// What a step left for one after it, in the same run.
#[derive(Default)]
pub struct Left {
    /// The screen of the terminal a step watched before the other host went away.
    pub screen: Option<String>,
}

impl Lane {
    /// The window on the data folder the check runs with, and the plan `KOYO_LANE_PLAN` names.
    fn open() -> Result<Lane> {
        for needed in ["KOYO_DATA_DIR", "KOYO_CONFIG_DIR"] {
            if std::env::var_os(needed).is_none() {
                return Err(format!("set {needed} to the lane's, so the person's own stay out"));
            }
        }
        let plan = env_path("KOYO_LANE_PLAN")?;
        let out = env_path("KOYO_LANE_OUT")?;
        let plan = Plan::read(&plan)?;
        let control = out.join("control");
        std::fs::create_dir_all(&control).map_err(|error| error.to_string())?;
        crate::sight::count_unseen(true);
        let mut drawn = Drawn::open_as_app(out)?;
        let notices = Rc::new(RefCell::new(Vec::new()));
        let heard = Rc::clone(&notices);
        let subscription = drawn.cx.update(|cx| {
            cx.subscribe(&remote_access(cx), move |_, event, _| {
                if let Event::Joined(member) = event {
                    heard.borrow_mut().push(joining(member));
                }
            })
        });
        drawn.draw()?;
        Ok(Lane {
            drawn,
            plan,
            control,
            step: String::new(),
            seen: Vec::new(),
            notices,
            _notices: subscription,
            left: Left::default(),
        })
    }

    /// Takes `step` with the area that has it, and saves its picture, its words and its result.
    fn take(&mut self, step: &Step, areas: &[Steps]) -> Ran {
        self.step.clone_from(&step.id);
        self.seen.clear();
        let ran = match areas.iter().find_map(|area| area(&step.id)) {
            Some(take) => take(self, step),
            None => Err(format!("{} isn't a step this check takes", step.id)),
        };
        let kept = self.keep(&ran);
        match (ran, kept) {
            (Ok(why), Ok(())) => Ok(why),
            (Err(why), _) => Err(why),
            (Ok(_), Err(why)) => Err(format!("its result couldn't be kept: {why}")),
        }
    }

    /// Saves the step's picture, words and result.
    fn keep(&mut self, ran: &Ran) -> Result<()> {
        self.picture("")?;
        let words = self.seen.join("\n") + "\n";
        let out = self.drawn.out().to_owned();
        let write = |name: String, text: &str| {
            std::fs::write(out.join(name), text).map_err(|error| error.to_string())
        };
        write(format!("{}.txt", self.step), &words)?;
        let result = match ran {
            Ok(why) => format!("pass {}\n", one_line(why)),
            Err(why) => format!("fail {}\n", one_line(why)),
        };
        write(format!("{}.result", self.step), &result)
    }

    /// Notes `words`, what the step relied on, for its text file.
    pub fn saw(&mut self, words: impl Into<String>) {
        self.seen.push(words.into());
    }

    /// Notes each of `words`, under `what`.
    pub fn saw_all(&mut self, what: &str, words: &[String]) {
        self.saw(format!("{what}:"));
        for word in words {
            self.saw(format!("  {word}"));
        }
    }

    /// Fails the step, saying `why`, unless `holds`.
    pub fn expect(&mut self, holds: bool, why: impl Into<String>) -> Result<()> {
        if holds {
            Ok(())
        } else {
            let why = why.into();
            self.saw(format!("expected: {why}"));
            Err(why)
        }
    }

    /// Fails the step unless one of `words`, what's on screen, holds `wanted`.
    pub fn expect_words(&mut self, words: &[String], wanted: &str) -> Result<()> {
        let there = words.iter().any(|word| word.contains(wanted));
        self.expect(there, format!("\"{wanted}\" on screen"))
    }

    /// Fails the step unless `words` hold the plan's own words for it, if it gives any.
    pub fn expect_planned(&mut self, step: &Step, words: &[String]) -> Result<()> {
        match &step.expect {
            Some(wanted) => self.expect_words(words, wanted),
            None => Ok(()),
        }
    }

    /// Saves the window as `<step><suffix>.png`, and the dialog open over it, if one is, as
    /// `<step><suffix>-dialog.png`.
    pub fn picture(&mut self, suffix: &str) -> Result<()> {
        let name = format!("{}{suffix}", self.step);
        self.drawn.save(&format!("{name}.png"))?;
        if self.drawn.cx.read(modal::window).is_some() {
            self.drawn.save_dialog(&format!("{name}-dialog.png"))?;
        }
        Ok(())
    }

    /// What remote access said once since the check started, as notices.
    pub fn notices(&self) -> Vec<String> {
        self.notices.borrow().clone()
    }

    /// Draws until remote access said more than `heard` notices.
    pub fn until_notices(&mut self, heard: usize) -> Result<()> {
        let notices = Rc::clone(&self.notices);
        self.until("a device said to have joined", move |_| Ok(notices.borrow().len() > heard))
    }

    /// Draws until `done`, as long as the plan's patience, failing with `what` it waited for.
    pub fn until(&mut self, what: &str, done: impl FnMut(&mut Drawn) -> Result<bool>) -> Result<()> {
        let patience = self.plan.patience();
        (self.drawn.until(patience, done))
            .map_err(|error| format!("waited for {what}: {error}"))
    }

    /// Asks for what only someone outside can do: writes `control/<wait>.waiting` saying
    /// `asked`, and draws until `control/<wait>.go` is there, as long as the plan's `outside`.
    /// What the `.go` file says.
    pub fn outside(&mut self, wait: &str, asked: &str) -> Result<String> {
        self.outside_watching(wait, asked, |_| {})
    }

    /// [`Self::outside`], `watch` looking at the window at each frame meanwhile, as what's done
    /// outside changes what it shows before the `.go` file is written.
    pub fn outside_watching(
        &mut self,
        wait: &str,
        asked: &str,
        mut watch: impl FnMut(&mut Drawn),
    ) -> Result<String> {
        let go = self.control.join(format!("{wait}.go"));
        let _ = std::fs::remove_file(&go);
        let waiting = self.control.join(format!("{wait}.waiting"));
        std::fs::write(&waiting, format!("{asked}\n")).map_err(|error| error.to_string())?;
        self.saw(format!("asked, as {wait}: {asked}"));
        let patience = self.plan.outside();
        let came = self.drawn.until(patience, |drawn| {
            watch(drawn);
            Ok(go.exists())
        });
        came.map_err(|error| format!("nobody wrote control/{wait}.go: {error}"))?;
        let said = std::fs::read_to_string(&go).unwrap_or_default();
        let _ = std::fs::remove_file(&waiting);
        Ok(said.trim().to_owned())
    }

    /// What `control/<name>` says, which someone outside put there.
    pub fn control_file(&self, name: &str) -> Result<String> {
        let path = self.control.join(name);
        std::fs::read_to_string(&path)
            .map(|text| text.trim().to_owned())
            .map_err(|error| format!("can't read control/{name}: {error}"))
    }

    /// Where the step's own files go, named `name` after the step's id.
    pub fn file(&self, name: &str) -> PathBuf {
        self.drawn.out().join(format!("{}-{name}", self.step))
    }

    /// Clicks the middle of `at` in `window`, as a person does, and draws.
    pub fn click_in(&mut self, window: AnyWindowHandle, at: Point<Pixels>) -> Result<()> {
        self.drawn.cx.simulate_click(window, at, Modifiers::default());
        self.drawn.draw()
    }

    /// Clicks what the app noted as `name` (`crate::visual::noting`) in `window`, once it's drawn.
    pub fn click_noted(&mut self, window: AnyWindowHandle, name: &str) -> Result<()> {
        let noted = name.to_owned();
        self.until(&format!("{name} drawn"), |_| Ok(super::noted(&noted).is_some()))?;
        let at = super::noted(name).ok_or_else(|| format!("{name} wasn't drawn"))?.center();
        self.click_in(window, at)
    }

    /// Types `text` in `window` where the keyboard is, as a person does, and draws.
    pub fn type_in(&mut self, window: AnyWindowHandle, text: &str) -> Result<()> {
        self.drawn.cx.simulate_input(window, text);
        self.drawn.draw()
    }

    /// Presses `key` in `window`, and draws.
    pub fn press_in(&mut self, window: AnyWindowHandle, key: &'static str) -> Result<()> {
        self.drawn.press(window, key)?;
        self.drawn.draw()
    }

    /// The dialog open now, its window.
    pub fn dialog(&mut self) -> Result<AnyWindowHandle> {
        self.drawn.draw()?;
        (self.drawn.cx.read(modal::window)).ok_or_else(|| "no dialog is open".into())
    }

    /// Closes the dialog open, if one is, as Escape does.
    pub fn close_dialog(&mut self) -> Result<()> {
        self.drawn.cx.update(modal::close);
        self.drawn.draw()
    }
}

/// The path the variable `name` holds.
fn env_path(name: &str) -> Result<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .ok_or_else(|| format!("set {name}"))
}

/// `text` on one line.
fn one_line(text: &str) -> String {
    let mut line = String::new();
    for (at, part) in text.lines().filter(|part| !part.trim().is_empty()).enumerate() {
        if at > 0 {
            line.push_str(" / ");
        }
        let _ = write!(line, "{}", part.trim());
    }
    line
}
