//! Each operation as the app carries it out ([`Run`]): its executor, answering its own output,
//! now or once its task is done; and, for an operation some of whose calls the person confirms,
//! the question they're asked, naming exactly what it would do ([`Confirms`]). A build holds
//! each operation to the catalog: one that has calls the person confirms asks a question, and
//! no other does.

use gpui_kit::{App, Task};
use koyo_app_api::rpc::Rpc;
use koyo_app_api::{ControlError, Operation, confirmed, confirms, ops};

use super::super::Caller;
use super::super::confirm::Question;
use super::{
    Exec, accounts, activity, app, browser, chat, desktop, device, file, pane, project, settings,
    tab, worktree,
};

/// An operation the app carries out.
pub(crate) trait Run: Rpc + 'static {
    /// Carries out a call of it with `input` for `caller`.
    fn run(caller: &Caller, input: Self::Input, cx: &mut App) -> Exec<Self::Output>;

    /// The question the person is asked before a call of it with `input` is carried out, for a
    /// call they confirm ([`Confirms`]); none for another.
    fn confirmation(
        caller: &Caller,
        input: &Self::Input,
        cx: &mut App,
    ) -> Option<Task<Result<Question, ControlError>>>;
}

/// An operation some of whose calls the person confirms.
pub(crate) trait Confirms: Run {
    /// The question the person is asked before a call of it with `input` is carried out, naming
    /// exactly what it would do; or why it can't be.
    fn question(
        caller: &Caller,
        input: &Self::Input,
        cx: &mut App,
    ) -> Task<Result<Question, ControlError>>;
}

/// Each operation's executor, and the question of each the person confirms.
macro_rules! run {
    ($(
        $op:ty => |$caller:pat_param, $input:pat_param, $cx:ident| $body:expr
        $(, asks |$asker:ident, $asked:ident, $acx:ident| $question:expr)?;
    )+) => {
        $(
            impl Run for $op {
                fn run(
                    caller: &Caller,
                    input: <$op as Operation>::Input,
                    cx: &mut App,
                ) -> Exec<<$op as Operation>::Output> {
                    let ($caller, $input, $cx) = (caller, input, cx);
                    $body
                }

                fn confirmation(
                    caller: &Caller,
                    input: &<$op as Operation>::Input,
                    cx: &mut App,
                ) -> Option<Task<Result<Question, ControlError>>> {
                    run!(@confirmation $op, caller, input, cx $(, $asker)?)
                }
            }

            $(
                impl Confirms for $op {
                    fn question(
                        $asker: &Caller,
                        $asked: &<$op as Operation>::Input,
                        $acx: &mut App,
                    ) -> Task<Result<Question, ControlError>> {
                        $question
                    }
                }
            )?

            run!(@held $op $(, $asker)?);
        )+
    };
    (@confirmation $op:ty, $caller:ident, $input:ident, $cx:ident) => {{
        let _ = ($caller, $input, $cx);
        None
    }};
    (@confirmation $op:ty, $caller:ident, $input:ident, $cx:ident, $asks:ident) => {
        confirmed::<$op>($input).then(|| <$op as Confirms>::question($caller, $input, $cx))
    };
    (@held $op:ty) => {
        const _: () = assert!(
            !confirms::<$op>(),
            concat!(stringify!($op), " has calls the person confirms, so it asks them a question"),
        );
    };
    (@held $op:ty, $asks:ident) => {
        const _: () = assert!(
            confirms::<$op>(),
            concat!(stringify!($op), " asks the person a question, so the catalog says they confirm it"),
        );
    };
}

run! {
    ops::app::AppStatus => |_, _, cx| Exec::Ready(Ok(app::status(cx)));
    ops::app::AppFocus => |_, _, cx| app::focus(cx);
    ops::app::LayoutSet => |_, input, cx| Exec::Ready(app::layout_set(&input, cx));
    ops::app::SettingsOpen => |_, input, cx| Exec::Ready(app::settings_open(input.page, cx));
    ops::app::SettingsClose => |_, _, cx| Exec::Ready(app::settings_close(cx));
    ops::project::ProjectList => |_, _, cx| Exec::Ready(project::list(cx));
    ops::project::ProjectAdd => |caller, input, cx| project::add(caller, &input, cx).into();
    ops::project::ProjectSelect => |_, input, cx| Exec::Ready(project::select(&input.project, cx));
    ops::project::ProjectRemove => |_, input, cx| project::remove(&input.project, cx).into();
    ops::project::ProjectMove => |_, input, cx| Exec::Ready(project::move_to(&input, cx));
    ops::worktree::WorktreeBranches => |caller, input, cx| worktree::branches(caller, input.project.as_deref(), cx).into();
    ops::worktree::WorktreeCreate => |caller, input, cx| worktree::create(caller, input, cx).into();
    ops::worktree::WorktreeSelect => |caller, input, cx| Exec::Ready(worktree::select(caller, &input, cx));
    ops::worktree::WorktreeDelete => |caller, input, cx| worktree::delete(caller, &input, cx).into(),
        asks |caller, input, cx| worktree::question(&caller.label(), caller, input, cx);
    ops::tab::TabList => |caller, input, cx| Exec::Ready(tab::list(caller, &input, cx));
    ops::tab::TabOpen => |caller, input, cx| tab::open(caller, &input, cx).into();
    ops::tab::TabSelect => |caller, input, cx| Exec::Ready(tab::select(caller, &input, cx));
    ops::tab::TabMove => |_, input, cx| Exec::Ready(tab::move_to(&input, cx));
    ops::tab::TabClose => |_, input, cx| Exec::Ready(tab::close(&input, true, cx)),
        asks |caller, input, cx| Task::ready(tab::close_question(&caller.label(), input, true, cx));
    ops::tab::TabReopen => |_, input, cx| Exec::Ready(tab::reopen(input.closed, cx));
    ops::pane::PaneSplit => |caller, input, cx| pane::split(caller, &input, cx).into();
    ops::pane::PaneFocus => |_, input, cx| Exec::Ready(pane::focus(input.pane, cx));
    ops::pane::PaneResize => |_, input, cx| Exec::Ready(pane::resize(&input, cx));
    ops::pane::PaneDetach => |_, input, cx| Exec::Ready(pane::detach(input.pane, cx));
    ops::pane::PaneClose => |_, input, cx| Exec::Ready(tab::close(&input, false, cx)),
        asks |caller, input, cx| Task::ready(tab::close_question(&caller.label(), input, false, cx));
    ops::file::FileOpen => |caller, input, cx| file::open(caller, &input, cx);
    ops::file::ChangesOpen => |caller, input, cx| file::changes_open(caller, &input, cx);
    ops::chat::ChatList => |caller, input, cx| chat::list(caller, &input, cx).into();
    ops::chat::ChatChoicesRead => |caller, input, cx| chat::choices(caller, &input, cx).into();
    ops::chat::ChatRead => |_, input, cx| chat::read(&input, cx).into();
    ops::chat::ChatOpen => |_, input, cx| Exec::Ready(chat::open(&input, cx));
    ops::chat::ChatCreate => |caller, input, cx| chat::create(caller, input, cx).into();
    ops::chat::ChatSend => |_, input, cx| chat::send(input, cx).into();
    ops::chat::ChatSet => |caller, input, cx| chat::set(caller, input, cx).into();
    ops::chat::ChatStop => |_, input, cx| Exec::Ready(chat::stop(&input, cx));
    ops::settings::SettingsGet => |_, _, cx| Exec::Ready(Ok(settings::get(cx)));
    ops::settings::SettingsSet => |_, input, cx| settings::set(input, cx).into();
    ops::activity::ActivityList => |caller, input, cx| Exec::Ready(Ok(activity::list(caller, &input, cx)));
    ops::accounts::ClaudeAccountsList => |_, _, cx| Exec::Ready(Ok(accounts::list(cx)));
    ops::accounts::GoogleAccountsList => |_, _, cx| Exec::Ready(Ok(accounts::list_google(cx)));
    ops::browser::BrowserList => |caller, _, cx| Exec::Ready(browser::list(caller, cx));
    ops::browser::BrowserClaim => |caller, input, cx| browser::claim(caller, &input, cx).into();
    ops::browser::BrowserRelease => |caller, input, cx| Exec::Ready(browser::release(caller, input.pane, cx));
    ops::browser::BrowserDuplicate => |caller, input, cx| browser::duplicate(caller, &input, cx).into();
    ops::browser::BrowserNavigate => |caller, input, cx| browser::navigate(caller, &input, cx).into();
    ops::browser::BrowserGo => |caller, input, cx| browser::go(caller, &input, cx).into();
    ops::browser::BrowserWait => |caller, input, cx| browser::wait(caller, &input, cx).into();
    ops::browser::BrowserRead => |caller, input, cx| browser::read(caller, &input, cx).into();
    ops::browser::BrowserSnapshot => |caller, input, cx| browser::snapshot(caller, &input, cx).into();
    ops::browser::BrowserScreenshot => |caller, input, cx| browser::screenshot(caller, &input, cx).into();
    ops::browser::BrowserEval => |caller, input, cx| browser::eval(caller, input, cx).into();
    ops::browser::BrowserClick => |caller, input, cx| browser::click(caller, input, cx).into();
    ops::browser::BrowserType => |caller, input, cx| browser::type_text(caller, input, cx).into();
    ops::browser::BrowserPressKey => |caller, input, cx| browser::press_key(caller, &input, cx).into();
    ops::browser::BrowserScroll => |caller, input, cx| browser::scroll(caller, input, cx).into();
    ops::browser::BrowserViewport => |caller, input, cx| browser::viewport(caller, &input, cx).into();
    ops::browser::BrowserDialog => |caller, input, cx| browser::dialog(caller, &input, cx).into();
    ops::browser::BrowserConsole => |caller, input, cx| browser::console(caller, &input, cx).into();
    ops::browser::BrowserNetwork => |caller, input, cx| browser::network(caller, &input, cx).into();
    ops::browser::BrowserUpload => |caller, input, cx| browser::upload(caller, input, cx).into();
    ops::desktop::DesktopOpen => |caller, input, cx| desktop::open(caller, input, cx);
    ops::desktop::DesktopWindows => |_, _, cx| desktop::windows(cx);
    ops::desktop::DesktopScreenshot => |_, input, cx| desktop::screenshot(&input, cx).into();
    ops::desktop::DesktopSnapshot => |_, input, cx| desktop::snapshot(&input, cx);
    ops::desktop::DesktopClick => |caller, input, cx| desktop::click(caller, &input, cx).into();
    ops::desktop::DesktopMove => |caller, input, cx| desktop::move_to(caller, &input, cx).into();
    ops::desktop::DesktopDrag => |caller, input, cx| desktop::drag(caller, &input, cx).into();
    ops::desktop::DesktopScroll => |caller, input, cx| desktop::scroll(caller, &input, cx).into();
    ops::desktop::DesktopType => |caller, input, cx| desktop::type_text(caller, &input, cx).into();
    ops::desktop::DesktopKey => |caller, input, cx| desktop::key(caller, input, cx);
    ops::desktop::DesktopFocus => |caller, input, cx| desktop::focus(caller, &input, cx);
    ops::desktop::DesktopTakeFocus => |caller, input, cx| desktop::take_focus(caller, input, cx);
    ops::desktop::DesktopReturnFocus => |_, _, cx| desktop::return_focus(cx);
    ops::desktop::DesktopWait => |_, input, cx| desktop::wait(&input, cx);
    ops::desktop::DesktopClose => |caller, input, cx| desktop::close(caller, &input, cx).into();
    ops::device::DeviceList => |_, _, cx| device::list(cx).into();
    ops::device::DeviceOpen => |caller, input, cx| device::open(caller, input, cx).into();
    ops::device::DeviceClose => |caller, input, cx| device::close(caller, &input, cx).into();
    ops::device::DeviceScreenshot => |caller, input, cx| device::screenshot(caller, &input, cx).into();
    ops::device::DeviceSnapshot => |caller, input, cx| device::snapshot(caller, &input, cx).into();
    ops::device::DeviceWait => |caller, input, cx| device::wait(caller, &input, cx).into();
    ops::device::DeviceTap => |caller, input, cx| device::tap(caller, &input, cx).into();
    ops::device::DeviceSwipe => |caller, input, cx| device::swipe(caller, &input, cx).into();
    ops::device::DeviceScroll => |caller, input, cx| device::scroll(caller, &input, cx).into();
    ops::device::DevicePinch => |caller, input, cx| device::pinch(caller, &input, cx).into();
    ops::device::DeviceType => |caller, input, cx| device::type_text(caller, &input, cx).into();
    ops::device::DeviceKey => |caller, input, cx| device::key(caller, &input, cx).into();
    ops::device::DeviceButton => |caller, input, cx| device::button(caller, &input, cx).into();
    ops::device::DeviceRotate => |caller, input, cx| device::rotate(caller, &input, cx).into();
    ops::device::DeviceApps => |caller, input, cx| device::apps(caller, &input, cx).into();
    ops::device::DeviceInstall => |caller, input, cx| device::install(caller, &input, cx).into();
    ops::device::DeviceLaunch => |caller, input, cx| device::launch(caller, &input, cx).into();
    ops::device::DeviceTerminate => |caller, input, cx| device::terminate(caller, &input, cx).into();
    ops::device::DeviceOpenUrl => |caller, input, cx| device::open_url(caller, &input, cx).into();
}
