//! The registry: one [`Command`] variant per operation, generated from one list, so adding
//! an operation is one line here, under the service of `koyo.app.v1` whose RPC it is, naming
//! that RPC's method and messages, plus its types under `ops` and their conversions under
//! `convert`. From the list come each operation's [`Rpc`], a call of any of them by its typed
//! input ([`Command::visit`]), a store of something of each operation's own
//! ([`PerOperation`]), and the services the app and the stand-in serve.

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::Invalid;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tonic::{Request, Response, Status};

use crate::rpc::{Clients, Rpc};
use crate::{ControlError, Descriptor, Hints, Info, Operation, Scope, scopes};

/// An operation that is in the registry, so it has its own of a [`PerOperation`].
/// Implemented by the registry macro only.
pub trait Registered: Operation {
    /// This operation's own of `all`.
    fn of<F: Family>(all: &mut PerOperation<F>) -> &mut F::Of<Self>
    where
        Self: Sized;
}

/// What a call of an operation does with its typed input: [`Command::visit`] calls it with the
/// command's operation and input.
pub trait Visit {
    /// What it gives.
    type Out;

    /// Does it with `input`, of the operation `Op`.
    fn visit<Op: Rpc>(self, input: Op::Input) -> Self::Out;
}

/// A kind of thing each operation has one of, of its own types: [`PerOperation`] holds one for
/// each.
pub trait Family {
    /// What operation `Op` has.
    type Of<Op: Operation>: Default + Keeps;
}

/// Something that keeps what it holds by a key, and lets one go.
pub trait Keeps {
    /// Lets go of what it keeps by `key`.
    fn let_go(&mut self, key: &str);
}

macro_rules! registry {
    ($($field:ident $server:ident::{$service:ident, $make:ident} {
        $($variant:ident => $op:ty, $method:ident($request:ident, $response:ident),)+
    })+) => {
        /// One call: the operation's name as `operation` and its typed input as `input`.
        /// The variants' `snake_case` names are the operations' [`Operation::NAME`]s; a
        /// test holds them equal.
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(tag = "operation", content = "input", rename_all = "snake_case")]
        pub enum Command {
            $($(
                #[doc = concat!("See [`", stringify!($op), "`].")]
                $variant(<$op as Operation>::Input),
            )+)+
        }

        impl Command {
            /// What the catalog says about the operation.
            pub fn info(&self) -> Info {
                match self {
                    $($(Command::$variant(_) => Info::of::<$op>(),)+)+
                }
            }

            /// Every scope this call needs, given its input: the operation's, then its
            /// [`Operation::ALSO`] when the input asks for them ([`Operation::needs_also`]).
            pub fn scopes(&self) -> Vec<Scope> {
                match self {
                    $($(Command::$variant(input) => scopes::<$op>(input),)+)+
                }
            }

            /// Has `visitor` do what it does with the operation's typed input.
            pub fn visit<V: Visit>(self, visitor: V) -> V::Out {
                match self {
                    $($(Command::$variant(input) => visitor.visit::<$op>(input),)+)+
                }
            }
        }

        /// One of `F`'s for each operation, each of that operation's types.
        pub struct PerOperation<F: Family> {
            $($($method: F::Of<$op>,)+)+
        }

        impl<F: Family> Default for PerOperation<F> {
            fn default() -> Self {
                PerOperation {
                    $($($method: Default::default(),)+)+
                }
            }
        }

        impl<F: Family> PerOperation<F> {
            /// Has the one of the operation named `name` let go of what it keeps by `key`.
            pub fn let_go(&mut self, name: &str, key: &str) {
                $($(
                    if name == <$op as Operation>::NAME {
                        return self.$method.let_go(key);
                    }
                )+)+
            }
        }

        $($(
            impl Registered for $op {
                fn of<F: Family>(all: &mut PerOperation<F>) -> &mut F::Of<Self> {
                    &mut all.$method
                }
            }

            impl Rpc for $op {
                type Request = pb::$request;
                type Response = pb::$response;

                fn request(input: Self::Input) -> Result<pb::$request, Invalid> {
                    koyo_rpc::call::converted(input)
                }

                fn input(request: pb::$request) -> Result<Self::Input, Invalid> {
                    request.try_into()
                }

                fn response(output: Self::Output) -> pb::$response {
                    output.into()
                }

                fn output(response: pb::$response) -> Result<Self::Output, Invalid> {
                    response.try_into()
                }

                async fn send(
                    mut clients: Clients,
                    request: Request<pb::$request>,
                ) -> Result<Response<pb::$response>, Status> {
                    clients.$field.$method(request).await
                }
            }
        )+)+

        /// Every operation's catalog entry with its schemas, in registry order.
        pub fn catalog() -> Vec<Descriptor> {
            vec![$($(Descriptor::of::<$op>(),)+)+]
        }

        /// Every operation's [`Info`], in registry order, without building schemas.
        pub fn infos() -> Vec<Info> {
            vec![$($(Info::of::<$op>(),)+)+]
        }
    };
}

/// The [`Info`] of the operation named `name`, without building its schemas.
pub fn info(name: &str) -> Option<Info> {
    infos().into_iter().find(|info| info.name == name)
}

impl Command {
    /// The operation's tool name.
    pub fn name(&self) -> &'static str {
        self.info().name
    }

    /// The scope every call of the operation needs.
    pub fn scope(&self) -> Scope {
        self.info().scope
    }

    /// How the operation behaves.
    pub fn hints(&self) -> Hints {
        self.info().hints
    }

    /// Whether the person confirms this call in the window first: the operation is
    /// confirmed, or this input makes it need `destructive`.
    pub fn confirmed(&self) -> bool {
        self.info().confirm || self.scopes().contains(&Scope::Destructive)
    }

    /// The call named `operation` with `input`, as a tool call or the command line gives it.
    ///
    /// # Errors
    /// `invalid_input` when no operation has that name, or the input isn't its input (an
    /// unknown or missing field, a wrong type); the message says which.
    pub fn parse(operation: &str, input: Value) -> Result<Command, ControlError> {
        if info(operation).is_none() {
            return Err(ControlError::invalid_input(format!(
                "Koyo has no operation named `{operation}`."
            )));
        }
        let input = if input.is_null() {
            Value::Object(serde_json::Map::new())
        } else {
            input
        };
        let call = serde_json::json!({ "operation": operation, "input": input });
        Command::deserialize(call).map_err(|error| {
            ControlError::invalid_input(format!("The input of {operation} is invalid: {error}"))
        })
    }
}

/// The list of every operation by the service whose RPC it is, handed to the macro `$then`
/// after whatever else it's given: each service by its field of [`Clients`], the module of
/// `koyo_proto::app::v1` that has its trait and its server, and those two, then each of its
/// operations by its [`Command`] variant, its type, its RPC's method and that RPC's messages. The registry here
/// makes the command, the catalog and each [`Rpc`]; the app and the stand-in their services,
/// given the RPCs of their own (the session's and the follows').
#[macro_export]
macro_rules! with_operations {
    ($then:ident $(, $($given:tt)+)?) => {
        $then! {
            $($($given)+)?
            app app_service_server::{AppService, AppServiceServer} {
                AppStatus => $crate::ops::app::AppStatus, get_app_status(GetAppStatusRequest, GetAppStatusResponse),
                AppFocus => $crate::ops::app::AppFocus, focus_app(FocusAppRequest, FocusAppResponse),
                LayoutSet => $crate::ops::app::LayoutSet, set_layout(SetLayoutRequest, SetLayoutResponse),
                SettingsOpen => $crate::ops::app::SettingsOpen, open_settings(OpenSettingsRequest, OpenSettingsResponse),
                SettingsClose => $crate::ops::app::SettingsClose, close_settings(CloseSettingsRequest, CloseSettingsResponse),
                ActivityList => $crate::ops::activity::ActivityList, list_activity(ListActivityRequest, ListActivityResponse),
                ClaudeAccountsList => $crate::ops::accounts::ClaudeAccountsList, list_claude_accounts(ListClaudeAccountsRequest, ListClaudeAccountsResponse),
                GoogleAccountsList => $crate::ops::accounts::GoogleAccountsList, list_google_accounts(ListGoogleAccountsRequest, ListGoogleAccountsResponse),
            }
            projects projects_service_server::{ProjectsService, ProjectsServiceServer} {
                ProjectList => $crate::ops::project::ProjectList, list_projects(ListProjectsRequest, ListProjectsResponse),
                ProjectAdd => $crate::ops::project::ProjectAdd, add_project(AddProjectRequest, AddProjectResponse),
                ProjectSelect => $crate::ops::project::ProjectSelect, select_project(SelectProjectRequest, SelectProjectResponse),
                ProjectRemove => $crate::ops::project::ProjectRemove, remove_project(RemoveProjectRequest, RemoveProjectResponse),
                ProjectMove => $crate::ops::project::ProjectMove, move_project(MoveProjectRequest, MoveProjectResponse),
                WorktreeBranches => $crate::ops::worktree::WorktreeBranches, list_branches(ListBranchesRequest, ListBranchesResponse),
                WorktreeCreate => $crate::ops::worktree::WorktreeCreate, create_worktree(CreateWorktreeRequest, CreateWorktreeResponse),
                WorktreeSelect => $crate::ops::worktree::WorktreeSelect, select_worktree(SelectWorktreeRequest, SelectWorktreeResponse),
                WorktreeDelete => $crate::ops::worktree::WorktreeDelete, delete_worktree(DeleteWorktreeRequest, DeleteWorktreeResponse),
            }
            tabs tabs_service_server::{TabsService, TabsServiceServer} {
                TabList => $crate::ops::tab::TabList, list_tabs(ListTabsRequest, ListTabsResponse),
                TabOpen => $crate::ops::tab::TabOpen, open_tab(OpenTabRequest, OpenTabResponse),
                TabSelect => $crate::ops::tab::TabSelect, select_tab(SelectTabRequest, SelectTabResponse),
                TabMove => $crate::ops::tab::TabMove, move_tab(MoveTabRequest, MoveTabResponse),
                TabClose => $crate::ops::tab::TabClose, close_tab(CloseTabRequest, CloseTabResponse),
                TabReopen => $crate::ops::tab::TabReopen, reopen(ReopenRequest, ReopenResponse),
                PaneSplit => $crate::ops::pane::PaneSplit, split_pane(SplitPaneRequest, SplitPaneResponse),
                PaneFocus => $crate::ops::pane::PaneFocus, focus_pane(FocusPaneRequest, FocusPaneResponse),
                PaneResize => $crate::ops::pane::PaneResize, resize_pane(ResizePaneRequest, ResizePaneResponse),
                PaneDetach => $crate::ops::pane::PaneDetach, detach_pane(DetachPaneRequest, DetachPaneResponse),
                PaneClose => $crate::ops::pane::PaneClose, close_pane(ClosePaneRequest, ClosePaneResponse),
                FileOpen => $crate::ops::file::FileOpen, open_file(OpenFileRequest, OpenFileResponse),
                ChangesOpen => $crate::ops::file::ChangesOpen, open_changes(OpenChangesRequest, OpenChangesResponse),
            }
            browser browser_service_server::{BrowserService, BrowserServiceServer} {
                BrowserList => $crate::ops::browser::BrowserList, list_pages(ListPagesRequest, ListPagesResponse),
                BrowserNavigate => $crate::ops::browser::BrowserNavigate, navigate_page(NavigatePageRequest, NavigatePageResponse),
                BrowserGo => $crate::ops::browser::BrowserGo, navigate_page_history(NavigatePageHistoryRequest, NavigatePageHistoryResponse),
                BrowserRead => $crate::ops::browser::BrowserRead, read_page(ReadPageRequest, ReadPageResponse),
                BrowserSnapshot => $crate::ops::browser::BrowserSnapshot, snapshot_page(SnapshotPageRequest, SnapshotPageResponse),
                BrowserScreenshot => $crate::ops::browser::BrowserScreenshot, screenshot_page(ScreenshotPageRequest, ScreenshotPageResponse),
                BrowserEval => $crate::ops::browser::BrowserEval, evaluate_in_page(EvaluateInPageRequest, EvaluateInPageResponse),
                BrowserClick => $crate::ops::browser::BrowserClick, click_in_page(ClickInPageRequest, ClickInPageResponse),
                BrowserType => $crate::ops::browser::BrowserType, type_in_page(TypeInPageRequest, TypeInPageResponse),
                BrowserPressKey => $crate::ops::browser::BrowserPressKey, press_key_in_page(PressKeyInPageRequest, PressKeyInPageResponse),
                BrowserScroll => $crate::ops::browser::BrowserScroll, scroll_page(ScrollPageRequest, ScrollPageResponse),
                BrowserWait => $crate::ops::browser::BrowserWait, wait_for_page(WaitForPageRequest, WaitForPageResponse),
                BrowserViewport => $crate::ops::browser::BrowserViewport, set_page_viewport(SetPageViewportRequest, SetPageViewportResponse),
                BrowserDialog => $crate::ops::browser::BrowserDialog, answer_page_dialog(AnswerPageDialogRequest, AnswerPageDialogResponse),
                BrowserConsole => $crate::ops::browser::BrowserConsole, read_page_console(ReadPageConsoleRequest, ReadPageConsoleResponse),
                BrowserNetwork => $crate::ops::browser::BrowserNetwork, read_page_network(ReadPageNetworkRequest, ReadPageNetworkResponse),
                BrowserUpload => $crate::ops::browser::BrowserUpload, upload_to_page(UploadToPageRequest, UploadToPageResponse),
                BrowserClaim => $crate::ops::browser::BrowserClaim, claim_page(ClaimPageRequest, ClaimPageResponse),
                BrowserRelease => $crate::ops::browser::BrowserRelease, release_page(ReleasePageRequest, ReleasePageResponse),
                BrowserDuplicate => $crate::ops::browser::BrowserDuplicate, duplicate_page(DuplicatePageRequest, DuplicatePageResponse),
            }
            desktop desktop_service_server::{DesktopService, DesktopServiceServer} {
                DesktopOpen => $crate::ops::desktop::DesktopOpen, open_desktop_app(OpenDesktopAppRequest, OpenDesktopAppResponse),
                DesktopWindows => $crate::ops::desktop::DesktopWindows, list_desktop_windows(ListDesktopWindowsRequest, ListDesktopWindowsResponse),
                DesktopScreenshot => $crate::ops::desktop::DesktopScreenshot, screenshot_desktop(ScreenshotDesktopRequest, ScreenshotDesktopResponse),
                DesktopSnapshot => $crate::ops::desktop::DesktopSnapshot, snapshot_desktop(SnapshotDesktopRequest, SnapshotDesktopResponse),
                DesktopClick => $crate::ops::desktop::DesktopClick, click_on_desktop(ClickOnDesktopRequest, ClickOnDesktopResponse),
                DesktopMove => $crate::ops::desktop::DesktopMove, move_desktop_pointer(MoveDesktopPointerRequest, MoveDesktopPointerResponse),
                DesktopDrag => $crate::ops::desktop::DesktopDrag, drag_on_desktop(DragOnDesktopRequest, DragOnDesktopResponse),
                DesktopScroll => $crate::ops::desktop::DesktopScroll, scroll_on_desktop(ScrollOnDesktopRequest, ScrollOnDesktopResponse),
                DesktopType => $crate::ops::desktop::DesktopType, type_on_desktop(TypeOnDesktopRequest, TypeOnDesktopResponse),
                DesktopKey => $crate::ops::desktop::DesktopKey, press_desktop_keys(PressDesktopKeysRequest, PressDesktopKeysResponse),
                DesktopFocus => $crate::ops::desktop::DesktopFocus, focus_desktop_window(FocusDesktopWindowRequest, FocusDesktopWindowResponse),
                DesktopTakeFocus => $crate::ops::desktop::DesktopTakeFocus, take_desktop_focus(TakeDesktopFocusRequest, TakeDesktopFocusResponse),
                DesktopReturnFocus => $crate::ops::desktop::DesktopReturnFocus, return_desktop_focus(ReturnDesktopFocusRequest, ReturnDesktopFocusResponse),
                DesktopWait => $crate::ops::desktop::DesktopWait, wait_for_desktop(WaitForDesktopRequest, WaitForDesktopResponse),
                DesktopClose => $crate::ops::desktop::DesktopClose, close_on_desktop(CloseOnDesktopRequest, CloseOnDesktopResponse),
            }
            devices device_service_server::{DeviceService, DeviceServiceServer} {
                DeviceList => $crate::ops::device::DeviceList, list_devices(ListDevicesRequest, ListDevicesResponse),
                DeviceOpen => $crate::ops::device::DeviceOpen, open_device(OpenDeviceRequest, OpenDeviceResponse),
                DeviceClose => $crate::ops::device::DeviceClose, close_device(CloseDeviceRequest, CloseDeviceResponse),
                DeviceScreenshot => $crate::ops::device::DeviceScreenshot, screenshot_device(ScreenshotDeviceRequest, ScreenshotDeviceResponse),
                DeviceSnapshot => $crate::ops::device::DeviceSnapshot, snapshot_device(SnapshotDeviceRequest, SnapshotDeviceResponse),
                DeviceWait => $crate::ops::device::DeviceWait, wait_for_device(WaitForDeviceRequest, WaitForDeviceResponse),
                DeviceTap => $crate::ops::device::DeviceTap, tap_device(TapDeviceRequest, TapDeviceResponse),
                DeviceSwipe => $crate::ops::device::DeviceSwipe, swipe_device(SwipeDeviceRequest, SwipeDeviceResponse),
                DeviceScroll => $crate::ops::device::DeviceScroll, scroll_device(ScrollDeviceRequest, ScrollDeviceResponse),
                DevicePinch => $crate::ops::device::DevicePinch, pinch_device(PinchDeviceRequest, PinchDeviceResponse),
                DeviceType => $crate::ops::device::DeviceType, type_on_device(TypeOnDeviceRequest, TypeOnDeviceResponse),
                DeviceKey => $crate::ops::device::DeviceKey, press_device_keys(PressDeviceKeysRequest, PressDeviceKeysResponse),
                DeviceButton => $crate::ops::device::DeviceButton, press_device_button(PressDeviceButtonRequest, PressDeviceButtonResponse),
                DeviceRotate => $crate::ops::device::DeviceRotate, rotate_device(RotateDeviceRequest, RotateDeviceResponse),
                DeviceApps => $crate::ops::device::DeviceApps, list_device_apps(ListDeviceAppsRequest, ListDeviceAppsResponse),
                DeviceInstall => $crate::ops::device::DeviceInstall, install_device_app(InstallDeviceAppRequest, InstallDeviceAppResponse),
                DeviceLaunch => $crate::ops::device::DeviceLaunch, launch_device_app(LaunchDeviceAppRequest, LaunchDeviceAppResponse),
                DeviceTerminate => $crate::ops::device::DeviceTerminate, terminate_device_app(TerminateDeviceAppRequest, TerminateDeviceAppResponse),
                DeviceOpenUrl => $crate::ops::device::DeviceOpenUrl, open_url_on_device(OpenUrlOnDeviceRequest, OpenUrlOnDeviceResponse),
            }
            chats chats_service_server::{ChatsService, ChatsServiceServer} {
                ChatList => $crate::ops::chat::ChatList, list_chats(ListChatsRequest, ListChatsResponse),
                ChatChoices => $crate::ops::chat::ChatChoicesRead, get_chat_choices(GetChatChoicesRequest, GetChatChoicesResponse),
                ChatRead => $crate::ops::chat::ChatRead, read_chat(ReadChatRequest, ReadChatResponse),
                ChatOpen => $crate::ops::chat::ChatOpen, open_chat(OpenChatRequest, OpenChatResponse),
                ChatCreate => $crate::ops::chat::ChatCreate, create_chat(CreateChatRequest, CreateChatResponse),
                ChatSend => $crate::ops::chat::ChatSend, send_to_chat(SendToChatRequest, SendToChatResponse),
                ChatSet => $crate::ops::chat::ChatSet, configure_chat(ConfigureChatRequest, ConfigureChatResponse),
                ChatStop => $crate::ops::chat::ChatStop, stop_chat(StopChatRequest, StopChatResponse),
            }
            settings settings_service_server::{SettingsService, SettingsServiceServer} {
                SettingsGet => $crate::ops::settings::SettingsGet, get_settings(GetSettingsRequest, GetSettingsResponse),
                SettingsSet => $crate::ops::settings::SettingsSet, set_settings(SetSettingsRequest, SetSettingsResponse),
            }
        }
    };
}

with_operations!(registry);
