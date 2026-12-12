//! The executors: each operation carried out on the window's shell, answering its output as
//! JSON. Reads and quick changes answer at once; what waits on git, the terminal daemon or a
//! file being written answers from a task, git's work off the UI thread. A destructive call
//! first has its question for the person made, naming exactly what it would do.

mod accounts;
mod activity;
mod app;
mod beside;
mod browser;
mod chat;
mod desktop;
mod device;
mod file;
mod info;
mod kept;
mod open;
mod pane;
mod project;
mod select;
mod settings;
mod tab;
mod worktree;

use gpui_kit::Task;
use koyo_app_control::{Command, ControlError};
use serde::Serialize;
use serde_json::Value;

use super::Caller;
use super::confirm::Question;
use super::seen::Seen;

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

/// Carries out `command` for the caller `seen` sees for, each executor lent the app by its
/// `Mac`.
pub(crate) fn run(seen: &mut Seen, command: Command) -> Exec {
    use Command as C;
    match command {
        C::AppStatus(_) => Exec::Ready(status_value(seen.mac().app())),
        C::AppFocus(_) => app::focus(seen.mac().app()),
        C::LayoutSet(input) => Exec::Ready(app::layout_set(&input, seen.mac().app())),
        C::SettingsOpen(input) => Exec::Ready(app::settings_open(input.page, seen.mac().app())),
        C::SettingsClose(_) => Exec::Ready(app::settings_close(seen.mac().app())),
        C::ProjectList(_) => Exec::Ready(project::list(seen.mac().app())),
        C::ProjectAdd(input) => project::add(seen.caller(), &input, seen.mac().app()).into(),
        C::ProjectSelect(input) => Exec::Ready(project::select(&input.project, seen.mac().app())),
        C::ProjectRemove(input) => project::remove(&input.project, seen.mac().app()).into(),
        C::ProjectMove(input) => Exec::Ready(project::move_to(&input, seen.mac().app())),
        C::WorktreeBranches(input) => {
            worktree::branches(seen.caller(), input.project.as_deref(), seen.mac().app()).into()
        }
        C::WorktreeCreate(input) => worktree::create(seen.caller(), input, seen.mac().app()).into(),
        C::WorktreeSelect(input) => Exec::Ready(worktree::select(seen.caller(), &input, seen.mac().app())),
        C::WorktreeDelete(input) => worktree::delete(seen.caller(), &input, seen.mac().app()).into(),
        C::TabList(input) => Exec::Ready(tab::list(seen.caller(), &input, seen.mac().app())),
        C::TabOpen(input) => tab::open(seen.caller(), &input, seen.mac().app()).into(),
        C::TabSelect(input) => Exec::Ready(tab::select(seen.caller(), &input, seen.mac().app())),
        C::TabMove(input) => Exec::Ready(tab::move_to(&input, seen.mac().app())),
        C::TabClose(input) => Exec::Ready(tab::close(&input, true, seen.mac().app())),
        C::TabReopen(_) => Exec::Ready(tab::reopen(seen.mac().app())),
        C::PaneSplit(input) => pane::split(seen.caller(), &input, seen.mac().app()).into(),
        C::PaneFocus(input) => Exec::Ready(pane::focus(input.pane, seen.mac().app())),
        C::PaneResize(input) => Exec::Ready(pane::resize(&input, seen.mac().app())),
        C::PaneDetach(input) => Exec::Ready(pane::detach(input.pane, seen.mac().app())),
        C::PaneClose(input) => Exec::Ready(tab::close(&input, false, seen.mac().app())),
        C::FileOpen(input) => file::open(seen.caller(), &input, seen.mac().app()),
        C::FileSave(input) => file::save(&input, seen.mac().app()).into(),
        C::ChangesOpen(input) => Exec::Ready(file::changes_open(seen.caller(), &input, seen.mac().app())),
        C::ChatList(input) => chat::list(seen.caller(), &input, seen.mac().app()).into(),
        C::ChatChoices(input) => chat::choices(seen.caller(), &input, seen.mac().app()).into(),
        C::ChatRead(input) => chat::read(&input, seen.mac().app()).into(),
        C::ChatOpen(input) => Exec::Ready(chat::open(&input, seen.mac().app())),
        C::ChatCreate(input) => chat::create(seen.caller(), input, seen.mac().app()).into(),
        C::ChatSend(input) => chat::send(input, seen.mac().app()).into(),
        C::ChatSet(input) => chat::set(seen.caller(), input, seen.mac().app()).into(),
        C::ChatStop(input) => Exec::Ready(chat::stop(&input, seen.mac().app())),
        C::SettingsGet(_) => Exec::Ready(settings::get(seen.mac().app())),
        C::SettingsSet(input) => settings::set(input, seen.mac()).into(),
        C::ActivityList(input) => Exec::Ready(activity::list(seen.caller(), &input, seen.mac().app())),
        C::ClaudeAccountsList(_) => Exec::Ready(accounts::list(seen.mac().app())),
        C::GoogleAccountsList(_) => Exec::Ready(accounts::list_google(seen.mac().app())),
        C::BrowserList(_) => Exec::Ready(browser::list(seen.caller(), seen.mac().app())),
        C::BrowserClaim(input) => browser::claim(seen.caller(), &input, seen.mac().app()).into(),
        C::BrowserRelease(input) => Exec::Ready(browser::release(seen.caller(), input.pane, seen.mac().app())),
        C::BrowserDuplicate(input) => browser::duplicate(seen.caller(), &input, seen.mac().app()).into(),
        C::BrowserNavigate(input) => browser::navigate(seen.caller(), &input, seen.mac().app()).into(),
        C::BrowserGo(input) => browser::go(seen.caller(), &input, seen.mac().app()).into(),
        C::BrowserWait(input) => browser::wait(seen.caller(), &input, seen.mac().app()).into(),
        C::BrowserRead(input) => browser::read(seen.caller(), &input, seen.mac().app()).into(),
        C::BrowserSnapshot(input) => browser::snapshot(seen.caller(), &input, seen.mac().app()).into(),
        C::BrowserScreenshot(input) => browser::screenshot(seen.caller(), &input, seen.mac().app()).into(),
        C::BrowserEval(input) => browser::eval(seen.caller(), input, seen.mac().app()).into(),
        C::BrowserClick(input) => browser::click(seen.caller(), input, seen.mac().app()).into(),
        C::BrowserType(input) => browser::type_text(seen.caller(), input, seen.mac().app()).into(),
        C::BrowserPressKey(input) => browser::press_key(seen.caller(), &input, seen.mac().app()).into(),
        C::BrowserScroll(input) => browser::scroll(seen.caller(), input, seen.mac().app()).into(),
        C::BrowserViewport(input) => browser::viewport(seen.caller(), &input, seen.mac().app()).into(),
        C::BrowserDialog(input) => browser::dialog(seen.caller(), &input, seen.mac().app()).into(),
        C::BrowserConsole(input) => browser::console(seen.caller(), &input, seen.mac().app()).into(),
        C::BrowserNetwork(input) => browser::network(seen.caller(), &input, seen.mac().app()).into(),
        C::BrowserUpload(input) => browser::upload(seen.caller(), input, seen.mac()).into(),
        C::DesktopOpen(input) => desktop::open(seen.caller(), input, seen.mac().app()),
        C::DesktopWindows(_) => desktop::windows(seen.mac().app()),
        C::DesktopScreenshot(input) => desktop::screenshot(&input, seen.mac().app()).into(),
        C::DesktopSnapshot(input) => desktop::snapshot(&input, seen.mac().app()),
        C::DesktopClick(input) => desktop::click(seen.caller(), &input, seen.mac().app()).into(),
        C::DesktopMove(input) => desktop::move_to(seen.caller(), &input, seen.mac().app()).into(),
        C::DesktopDrag(input) => desktop::drag(seen.caller(), &input, seen.mac().app()).into(),
        C::DesktopScroll(input) => desktop::scroll(seen.caller(), &input, seen.mac().app()).into(),
        C::DesktopType(input) => desktop::type_text(seen.caller(), &input, seen.mac().app()).into(),
        C::DesktopKey(input) => desktop::key(seen.caller(), input, seen.mac().app()),
        C::DesktopFocus(input) => desktop::focus(seen.caller(), &input, seen.mac().app()),
        C::DesktopTakeFocus(input) => desktop::take_focus(seen.caller(), input, seen.mac().app()),
        C::DesktopReturnFocus(_) => desktop::return_focus(seen.mac().app()),
        C::DesktopWait(input) => desktop::wait(&input, seen.mac().app()),
        C::DesktopClose(input) => desktop::close(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceList(_) => device::list(seen.mac()).into(),
        C::DeviceOpen(input) => device::open(seen.caller(), input, seen.mac()).into(),
        C::DeviceClose(input) => device::close(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceScreenshot(input) => device::screenshot(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceSnapshot(input) => device::snapshot(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceWait(input) => device::wait(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceTap(input) => device::tap(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceSwipe(input) => device::swipe(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceScroll(input) => device::scroll(seen.caller(), &input, seen.mac().app()).into(),
        C::DevicePinch(input) => device::pinch(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceType(input) => device::type_text(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceKey(input) => device::key(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceButton(input) => device::button(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceRotate(input) => device::rotate(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceApps(input) => device::apps(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceInstall(input) => device::install(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceLaunch(input) => device::launch(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceTerminate(input) => device::terminate(seen.caller(), &input, seen.mac().app()).into(),
        C::DeviceOpenUrl(input) => device::open_url(seen.caller(), &input, seen.mac().app()).into(),
    }
}

/// The question the person is asked before `command` is carried out, naming exactly what it
/// would do; or why it can't be.
pub(crate) fn question(
    seen: &mut Seen,
    command: &Command,
) -> Task<Result<Question, ControlError>> {
    let caller = seen.caller();
    let who = caller.label();
    let cx = seen.mac().app();
    match command {
        Command::WorktreeDelete(input) => worktree::question(&who, caller, input, cx),
        Command::TabClose(input) => Task::ready(tab::close_question(&who, input, true, cx)),
        Command::PaneClose(input) => Task::ready(tab::close_question(&who, input, false, cx)),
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
