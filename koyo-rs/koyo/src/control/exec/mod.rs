//! The executors: each operation carried out on the window's shell, answering its output as
//! JSON. Reads and quick changes answer at once; what waits on git, the terminal daemon or a
//! file being written answers from a task, git's work off the UI thread. A destructive call
//! first has its question for the person made, naming exactly what it would do.

mod accounts;
mod activity;
mod app;
mod beside;
pub(super) mod browser;
mod chat;
mod desktop;
mod device;
mod file;
mod pane;
mod project;
mod settings;
mod tab;
mod worktree;

use gpui_kit::Task;
use koyo_app_control::{Command, ControlError};
use serde::Serialize;
use serde_json::Value;

use super::Caller;
use super::confirm::Question;
use super::seen::{Mac, Seen};

pub(crate) use app::status_value;
#[cfg(test)]
pub(crate) use browser::{DECLINED_FOR, IDLE, OTHERS_WAIT, declines_kept};
pub(crate) use browser::{
    joined as client_joined, left as client_left, prune as consents_follow,
    rescope as consents_rescope,
};
pub(crate) use project::list as projects_value;
pub(crate) use settings::get as settings_value;
pub(crate) use tab::list_all as tabs_value;

/// An operation's answer: now, or once its task is done.
pub(crate) enum Exec {
    Ready(Result<Value, ControlError>),
    Later(Task<Result<Value, ControlError>>),
}

impl From<Result<Exec, ControlError>> for Exec {
    /// An operation that waits on a task, or why it couldn't start.
    fn from(started: Result<Exec, ControlError>) -> Exec {
        started.unwrap_or_else(|error| Exec::Ready(Err(error)))
    }
}

/// Carries out `command` for the caller `seen` sees for: an operation of the window through
/// `seen`'s resolvers, lists and acts, any other lent the app by its `Mac`.
pub(crate) fn run(seen: &mut Seen, command: Command) -> Exec {
    use Command as C;
    match command {
        C::AppStatus(_) => Exec::Ready(status_value(seen)),
        C::AppFocus(_) => app::focus(seen),
        C::LayoutSet(input) => Exec::Ready(app::layout_set(seen, &input)),
        C::SettingsOpen(input) => Exec::Ready(app::settings_open(seen, input.page)),
        C::SettingsClose(_) => Exec::Ready(app::settings_close(seen)),
        C::ProjectList(_) => Exec::Ready(project::list(seen)),
        C::ProjectAdd(input) => on_mac(seen, |caller, mac| project::add(caller, &input, mac.app()).into()),
        C::ProjectSelect(input) => Exec::Ready(project::select(seen, &input.project)),
        C::ProjectRemove(input) => on_mac(seen, |_, mac| project::remove(&input.project, mac.app()).into()),
        C::ProjectMove(input) => Exec::Ready(project::move_to(seen, &input)),
        C::WorktreeBranches(input) => worktree::branches(seen, input.project.as_deref()).into(),
        C::WorktreeCreate(input) => worktree::create(seen, input).into(),
        C::WorktreeSelect(input) => Exec::Ready(worktree::select(seen, &input)),
        C::WorktreeDelete(input) => worktree::delete(seen, &input).into(),
        C::TabList(input) => Exec::Ready(tab::list(seen, &input)),
        C::TabOpen(input) => Exec::Ready(tab::open(seen, &input)),
        C::TabSelect(input) => Exec::Ready(tab::select(seen, &input)),
        C::TabMove(input) => Exec::Ready(tab::move_to(seen, &input)),
        C::TabClose(input) => Exec::Ready(tab::close(seen, &input, true)),
        C::TabReopen(_) => Exec::Ready(tab::reopen(seen)),
        C::PaneSplit(input) => Exec::Ready(pane::split(seen, &input)),
        C::PaneFocus(input) => Exec::Ready(pane::focus(seen, input.pane)),
        C::PaneResize(input) => Exec::Ready(pane::resize(seen, &input)),
        C::PaneDetach(input) => Exec::Ready(pane::detach(seen, input.pane)),
        C::PaneClose(input) => Exec::Ready(tab::close(seen, &input, false)),
        C::FileOpen(input) => on_mac(seen, |caller, mac| file::open(caller, &input, mac.app())),
        C::FileSave(input) => on_mac(seen, |_, mac| file::save(&input, mac.app()).into()),
        C::ChangesOpen(input) => on_mac(seen, |caller, mac| Exec::Ready(file::changes_open(caller, &input, mac.app()))),
        C::ChatList(input) => chat::list(seen, &input).into(),
        C::ChatChoices(input) => chat::choices(seen, &input).into(),
        C::ChatRead(input) => chat::read(seen, &input).into(),
        C::ChatOpen(input) => Exec::Ready(chat::open(seen, &input)),
        C::ChatCreate(input) => chat::create(seen, input).into(),
        C::ChatSend(input) => chat::send(seen, input).into(),
        C::ChatSet(input) => chat::set(seen, input).into(),
        C::ChatStop(input) => Exec::Ready(chat::stop(seen, &input)),
        C::SettingsGet(_) => Exec::Ready(settings::get(seen)),
        C::SettingsSet(input) => settings::set(seen, input).into(),
        C::ActivityList(input) => Exec::Ready(activity::list(seen, &input)),
        C::ClaudeAccountsList(_) => on_mac(seen, |_, mac| Exec::Ready(accounts::list(mac.app()))),
        C::GoogleAccountsList(_) => on_mac(seen, |_, mac| Exec::Ready(accounts::list_google(mac.app()))),
        C::BrowserList(_) => on_mac(seen, |caller, mac| Exec::Ready(browser::list(caller, mac.app()))),
        C::BrowserClaim(input) => on_mac(seen, |caller, mac| browser::claim(caller, &input, mac.app()).into()),
        C::BrowserRelease(input) => on_mac(seen, |caller, mac| Exec::Ready(browser::release(caller, input.pane, mac.app()))),
        C::BrowserDuplicate(input) => on_mac(seen, |caller, mac| browser::duplicate(caller, &input, mac.app()).into()),
        C::BrowserNavigate(input) => on_mac(seen, |caller, mac| browser::navigate(caller, &input, mac.app()).into()),
        C::BrowserGo(input) => on_mac(seen, |caller, mac| browser::go(caller, &input, mac.app()).into()),
        C::BrowserWait(input) => on_mac(seen, |caller, mac| browser::wait(caller, &input, mac.app()).into()),
        C::BrowserRead(input) => on_mac(seen, |caller, mac| browser::read(caller, &input, mac.app()).into()),
        C::BrowserSnapshot(input) => on_mac(seen, |caller, mac| browser::snapshot(caller, &input, mac.app()).into()),
        C::BrowserScreenshot(input) => on_mac(seen, |caller, mac| browser::screenshot(caller, &input, mac.app()).into()),
        C::BrowserEval(input) => on_mac(seen, |caller, mac| browser::eval(caller, input, mac.app()).into()),
        C::BrowserClick(input) => on_mac(seen, |caller, mac| browser::click(caller, input, mac.app()).into()),
        C::BrowserType(input) => on_mac(seen, |caller, mac| browser::type_text(caller, input, mac.app()).into()),
        C::BrowserPressKey(input) => on_mac(seen, |caller, mac| browser::press_key(caller, &input, mac.app()).into()),
        C::BrowserScroll(input) => on_mac(seen, |caller, mac| browser::scroll(caller, input, mac.app()).into()),
        C::BrowserViewport(input) => on_mac(seen, |caller, mac| browser::viewport(caller, &input, mac.app()).into()),
        C::BrowserDialog(input) => on_mac(seen, |caller, mac| browser::dialog(caller, &input, mac.app()).into()),
        C::BrowserConsole(input) => on_mac(seen, |caller, mac| browser::console(caller, &input, mac.app()).into()),
        C::BrowserNetwork(input) => on_mac(seen, |caller, mac| browser::network(caller, &input, mac.app()).into()),
        C::BrowserUpload(input) => on_mac(seen, |caller, mac| browser::upload(caller, input, mac).into()),
        C::DesktopOpen(input) => on_mac(seen, |caller, mac| desktop::open(caller, input, mac.app())),
        C::DesktopWindows(_) => on_mac(seen, |_, mac| desktop::windows(mac.app())),
        C::DesktopScreenshot(input) => on_mac(seen, |_, mac| desktop::screenshot(&input, mac.app()).into()),
        C::DesktopSnapshot(input) => on_mac(seen, |_, mac| desktop::snapshot(&input, mac.app())),
        C::DesktopClick(input) => on_mac(seen, |caller, mac| desktop::click(caller, &input, mac.app()).into()),
        C::DesktopMove(input) => on_mac(seen, |caller, mac| desktop::move_to(caller, &input, mac.app()).into()),
        C::DesktopDrag(input) => on_mac(seen, |caller, mac| desktop::drag(caller, &input, mac.app()).into()),
        C::DesktopScroll(input) => on_mac(seen, |caller, mac| desktop::scroll(caller, &input, mac.app()).into()),
        C::DesktopType(input) => on_mac(seen, |caller, mac| desktop::type_text(caller, &input, mac.app()).into()),
        C::DesktopKey(input) => on_mac(seen, |caller, mac| desktop::key(caller, input, mac.app())),
        C::DesktopFocus(input) => on_mac(seen, |caller, mac| desktop::focus(caller, &input, mac.app())),
        C::DesktopTakeFocus(input) => on_mac(seen, |caller, mac| desktop::take_focus(caller, input, mac.app())),
        C::DesktopReturnFocus(_) => on_mac(seen, |_, mac| desktop::return_focus(mac.app())),
        C::DesktopWait(input) => on_mac(seen, |_, mac| desktop::wait(&input, mac.app())),
        C::DesktopClose(input) => on_mac(seen, |caller, mac| desktop::close(caller, &input, mac.app()).into()),
        C::DeviceList(_) => on_mac(seen, |_, mac| device::list(mac).into()),
        C::DeviceOpen(input) => on_mac(seen, |caller, mac| device::open(caller, input, mac).into()),
        C::DeviceClose(input) => on_mac(seen, |caller, mac| device::close(caller, &input, mac.app()).into()),
        C::DeviceScreenshot(input) => on_mac(seen, |caller, mac| device::screenshot(caller, &input, mac.app()).into()),
        C::DeviceSnapshot(input) => on_mac(seen, |caller, mac| device::snapshot(caller, &input, mac.app()).into()),
        C::DeviceWait(input) => on_mac(seen, |caller, mac| device::wait(caller, &input, mac.app()).into()),
        C::DeviceTap(input) => on_mac(seen, |caller, mac| device::tap(caller, &input, mac.app()).into()),
        C::DeviceSwipe(input) => on_mac(seen, |caller, mac| device::swipe(caller, &input, mac.app()).into()),
        C::DeviceScroll(input) => on_mac(seen, |caller, mac| device::scroll(caller, &input, mac.app()).into()),
        C::DevicePinch(input) => on_mac(seen, |caller, mac| device::pinch(caller, &input, mac.app()).into()),
        C::DeviceType(input) => on_mac(seen, |caller, mac| device::type_text(caller, &input, mac.app()).into()),
        C::DeviceKey(input) => on_mac(seen, |caller, mac| device::key(caller, &input, mac.app()).into()),
        C::DeviceButton(input) => on_mac(seen, |caller, mac| device::button(caller, &input, mac.app()).into()),
        C::DeviceRotate(input) => on_mac(seen, |caller, mac| device::rotate(caller, &input, mac.app()).into()),
        C::DeviceApps(input) => on_mac(seen, |caller, mac| device::apps(caller, &input, mac.app()).into()),
        C::DeviceInstall(input) => on_mac(seen, |caller, mac| device::install(caller, &input, mac.app()).into()),
        C::DeviceLaunch(input) => on_mac(seen, |caller, mac| device::launch(caller, &input, mac.app()).into()),
        C::DeviceTerminate(input) => on_mac(seen, |caller, mac| device::terminate(caller, &input, mac.app()).into()),
        C::DeviceOpenUrl(input) => on_mac(seen, |caller, mac| device::open_url(caller, &input, mac.app()).into()),
    }
}

/// Runs `work`, which reaches this Mac, with its caller and the Mac a caller of this Mac is lent;
/// a seat is refused it.
fn on_mac(seen: &mut Seen, work: impl FnOnce(&Caller, Mac<'_>) -> Exec) -> Exec {
    let caller = seen.caller();
    match seen.mac() {
        Ok(mac) => work(caller, mac),
        Err(error) => Exec::Ready(Err(error)),
    }
}

/// The question the person is asked before `command` is carried out, naming exactly what it
/// would do; or why it can't be.
pub(crate) fn question(
    seen: &mut Seen,
    command: &Command,
) -> Task<Result<Question, ControlError>> {
    let who = seen.caller().label();
    match command {
        Command::WorktreeDelete(input) => worktree::question(seen, &who, input),
        Command::TabClose(input) => Task::ready(tab::close_question(seen, &who, input, true)),
        Command::PaneClose(input) => Task::ready(tab::close_question(seen, &who, input, false)),
        other => Task::ready(Err(ControlError::internal(format!(
            "{} has no question to confirm it with.",
            other.name()
        )))),
    }
}

/// `value` as JSON.
pub(crate) fn output<T: Serialize>(value: &T) -> Result<Value, ControlError> {
    serde_json::to_value(value)
        .map_err(|error| ControlError::internal(format!("Koyo couldn't write its answer: {error}")))
}
