mod accounts;
mod agent_desktop;
mod ago;
mod beat;
mod blocking;
mod bottom;
mod browser;
#[cfg(test)]
mod budget;
mod button;
mod chat;
mod checklist;
mod checkout;
mod checkouts;
mod cli_chat;
mod control;
mod cut;
mod delete_worktree;
mod devices;
mod edit_menu;
mod editor;
mod fade;
mod files;
mod former_name;
mod gateway_feed;
mod glide;
mod go_to_file;
mod history;
mod hosted;
mod hosts;
mod kept_file;
mod key_contexts;
mod key_repeat;
mod keyboard;
mod launcher;
mod links;
mod list;
mod login_shell;
mod marks;
mod menu;
mod modal;
mod model;
#[cfg(target_os = "macos")]
mod native;
mod navigation;
mod new_worktree;
mod pane;
mod place;
mod pool_records;
mod popup;
mod projects;
mod providers;
mod quitting;
mod remote_access;
mod responsive;
mod right_panel;
mod ring;
mod settings;
mod settings_view;
mod shell;
mod sight;
mod spaces;
#[cfg(target_os = "macos")]
mod stall;
mod surfaces;
mod symbol;
mod terminals;
#[cfg(any(test, feature = "visual-check"))]
mod test_support;
mod theme;
mod toggle;
mod updates;
mod viewer;
#[cfg(feature = "visual-check")]
mod visual;
mod window_options;
mod workspace_service;
mod wrapped;

use std::process::ExitCode;

use futures::StreamExt as _;

use gpui_kit::{
    Action, App, AppContext as _, Context, Menu, MenuItem, Window, WindowBounds, px, size,
};

use blocking::Blocking;
use place::before::Naming;

/// Keeps this build's install, which every daemon runs from (`koyo_host::install::mac`), before
/// the first starts: why it couldn't goes to the log, and each daemon that can't start then says
/// so where it's used.
#[cfg(target_os = "macos")]
fn keep_install(may: Blocking<'_>) {
    if let Err(why) = koyo_host::install::mac::at_launch(env!("CARGO_PKG_VERSION"), may) {
        log::error!("{why}");
    }
}

/// What the app sets up before its first window, the visual check's included. This machine's
/// workspace service is found first, so each kept file the builds before kept by host and path
/// is carried over with what it names their projects and worktrees as its module reads it
/// (`place::before`): what names them, for the window's file still to be read.
fn init<'a>(cx: &mut App, may: Blocking<'a>) -> Naming<'a> {
    gpui_kit::init(cx);
    #[cfg(target_os = "macos")]
    keep_install(may);
    let settings_file = settings::file_path();
    let workspace = workspace_service::init(settings_file.as_deref(), cx, may);
    let naming = workspace_service::naming(workspace.as_ref(), may);
    settings::init(cx, settings_file, &naming, may);
    updates::init(cx, may);
    settings_view::init(cx);
    remote_access::init(cx);
    key_repeat::init(cx);
    theme::init(cx);
    shell::init(cx);
    history::init(cx, &naming, may);
    launcher::init(cx);
    quitting::init(cx);
    agent_desktop::init(cx);
    accounts::init(cx);
    agent_desktop::bind_keys(cx);
    devices::init(cx);
    devices::bind_keys(cx);
    browser::init(cx, &naming, may);
    editor::init(cx);
    viewer::init(cx);
    navigation::bind_keys(cx);
    cx.on_action(|_: &navigation::OpenSettings, cx| cx.defer(open_settings));
    shell::spaces::bind_keys(cx);
    go_to_file::init(cx);
    chat::init(cx, &naming, may);
    koyo_term::init(cx);
    let own = hosts::Own {
        terminals: terminals::own_terminals(),
        chats: chat::own_host(cx),
        workspace,
    };
    hosts::init(cx, own);
    if let Some(data) = settings::data_dir().filter(|_| !cfg!(test)) {
        gateway_feed::follow(&data, cx);
        remote_access::harnesses::follow(&data, cx);
    }
    terminals::init(cx);
    #[cfg(target_os = "macos")]
    native::init();
    keyboard::init(cx);
    edit_menu::init(cx);
    naming
}

/// Opens the window again, as the Dock, a quit asked over it or a control client does, with
/// what its file holds, read off the main thread (`shell::reopen`); `opened` hears how that
/// went once it's open.
pub fn reopen_main_window(
    cx: &mut App,
    opened: impl FnOnce(&gpui_kit::Result<()>, &mut App) + 'static,
) {
    if let Some(shared) = shell::live_shared(cx) {
        let bounds = main_bounds(cx);
        let result = shell::open_main_window(shared, bounds, cx).map(drop);
        return opened(&result, cx);
    }
    let open = |kept, cx: &mut App| open_main_window(cx, kept);
    shell::reopen(shell::KeptWindow::path(), open, opened, cx);
}

/// Opens `pages`, the pages macOS handed Koyo (`links.rs`), each as an unpinned page, the
/// last one shown, as a page opened from the launcher with no project is: a link from outside
/// belongs to no project. The window is opened again first if it was closed.
fn open_handed_pages(pages: Vec<String>, cx: &mut App) {
    in_main_window(cx, move |shell, window, cx| {
        for page in pages {
            shell.open_browser_tab(Some(page), (true, false), None, window, cx);
        }
    });
}

/// Hears the notifications the person clicks, for as long as the app runs ([`notification_clicked`]).
fn hear_notification_clicks(cx: &mut App) {
    let Some(mut clicks) = native::notifications::clicks() else {
        return;
    };
    cx.spawn(async move |cx| {
        while let Some(name) = clicks.next().await {
            cx.update(|cx| notification_clicked(&name, cx));
        }
    })
    .detach();
}

/// The notification named `name` was clicked: a chat's shows that chat in the window holding its
/// tab, or in the main window, opened again first if it was closed, for one with no tab; any
/// other only brings Koyo to the front.
fn notification_clicked(name: &str, cx: &mut App) {
    cx.activate(true);
    let Some((host, thread)) = native::notifications::chat_of(name) else {
        return;
    };
    let Some(host) = chat::notified_host(host, cx) else {
        return;
    };
    let thread = koyo_agent::ids::ThreadId(thread.to_owned());
    let holding = shell::live_shared(cx)
        .and_then(|shared| shared.read(cx).window_holding_chat(host, &thread));
    let show = move |shell: &mut shell::Shell, window: &mut Window, cx: &mut Context<_>| {
        window.activate_window();
        shell.open_chat(host, &thread, cx);
    };
    match holding.and_then(|(window, shell)| Some((window, shell.upgrade()?))) {
        Some(held) => in_window(held, show, cx),
        None => in_main_window(cx, show),
    }
}

/// Settings, asked for where the main window isn't, in a window torn off or with no window open:
/// shown in the main window, brought in front, and opened again first if it was closed.
fn open_settings(cx: &mut App) {
    in_main_window(cx, |shell, window, cx| {
        window.activate_window();
        let by = shell.win;
        shell
            .shared
            .update(cx, |shared, cx| shared.open_settings_page(by, None, cx));
    });
}

/// Check for Updates…, from the app's menu: the feed is read now, and Settings → About is
/// shown, whose Version row says it's checking and then what the feed answered
/// (`docs/updates.md` 1).
fn check_for_updates(cx: &mut App) {
    updates::check(cx);
    in_main_window(cx, |shell, _, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.open_settings_page(shell.win, Some(navigation::SettingsPage::About), cx);
        });
    });
}

/// The menu bar (`docs/layout.md` Menu bar), set once every key is bound, so each item shows the
/// key bound to it. macOS gives the first menu the app's name, and lists the window in the one
/// titled Window. The bar adds no route for a key: `AppKit` offers a key to the window's views
/// before the menu, so an item shows only a key the window takes wherever the item is enabled. A
/// command of the window or the app is unbound, or bound with no context to a key with ⌘ or ⌃;
/// a command of a page is heard by the page's own view alone and bound in its contexts, so it's
/// disabled outside a page. Go to File is the one exception: its ⌘P is bound outside a page only
/// (`!BrowserPage`), and in a page ⌘P is the page's Print, so some binding takes ⌘P wherever the
/// keyboard is. A page of the web's is offered a ⌘ or ⌃ key only after Koyo's bindings declined
/// it; the Editor's workbench is offered every key before Koyo's bindings, which take what it
/// hands back (`docs/native-layer.md` 7, `tests/menu_bar.rs`).
fn bar() -> Vec<Menu> {
    let named = |(name, action): (&'static str, Box<dyn Action>)| MenuItem::Action {
        name: name.into(),
        action,
        os_action: None,
        checked: false,
        disabled: false,
    };
    let help = |name, url: &str| MenuItem::action(name, chat::OpenLinkedPage { url: url.to_owned() });
    let [worktree, project, space] = shell::sidebar::foot::new_commands().map(named);
    let edit = edit_menu::items().into_iter().chain([
        MenuItem::separator(),
        MenuItem::action("Find in Page", browser::FindInPage),
        MenuItem::action("Find Next", browser::FindNext),
        MenuItem::action("Find Previous", browser::FindPrevious),
    ]);
    vec![
        Menu::new("Koyo").items([
            MenuItem::action("Check for Updates", updates::CheckForUpdates),
            MenuItem::action("Settings", navigation::OpenSettings),
            MenuItem::separator(),
            MenuItem::action("Quit Koyo", quitting::Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Tab", launcher::NewTab),
            MenuItem::action("New Chat", shell::NewChat),
            MenuItem::action("New Terminal", shell::NewTerminal),
            MenuItem::separator(),
            worktree,
            project,
            space,
            MenuItem::separator(),
            MenuItem::action("Go to File", go_to_file::GoToFile),
            MenuItem::separator(),
            MenuItem::action("Close Tab", shell::CloseTab),
            MenuItem::action("Reopen Closed Tab", shell::ReopenClosedTab),
            MenuItem::separator(),
            MenuItem::action("Print", browser::Print),
        ]),
        Menu::new("Edit").items(edit),
        Menu::new("View").items([
            MenuItem::action("Toggle Sidebar", shell::ToggleSidebar),
            MenuItem::action("Toggle Bottom Panel", shell::ToggleBottomPanel),
            MenuItem::separator(),
            MenuItem::action("Split Right", shell::SplitRight),
            MenuItem::action("Split Down", shell::SplitDown),
            MenuItem::separator(),
            MenuItem::action("Editor", editor::ShowEditor),
            MenuItem::action("Changes", editor::ShowChanges),
            MenuItem::action("Downloads", browser::ToggleDownloads),
        ]),
        Menu::new("Page").items([
            MenuItem::action("Open Address", launcher::OpenAddress),
            MenuItem::separator(),
            MenuItem::action("Back", browser::Back),
            MenuItem::action("Forward", browser::Forward),
            MenuItem::action("Reload", browser::Reload),
            MenuItem::separator(),
            MenuItem::action("Zoom In", browser::ZoomIn),
            MenuItem::action("Zoom Out", browser::ZoomOut),
            MenuItem::action("Actual Size", browser::ActualSize),
            MenuItem::separator(),
            MenuItem::action("Responsive Mode", browser::ToggleResponsive),
            MenuItem::action("DevTools", browser::ToggleDevTools),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", shell::Minimize),
            MenuItem::action("Zoom", shell::Zoom),
        ]),
        Menu::new("Help").items([
            help("Koyo Help", "https://github.com/repost-sh/koyo#readme"),
            help("Release Notes", "https://github.com/repost-sh/koyo/releases"),
        ]),
    ]
}

/// Has `act` act on the app's window, which is opened again first if it was closed.
fn in_main_window(
    cx: &mut App,
    act: impl FnOnce(&mut shell::Shell, &mut Window, &mut Context<shell::Shell>) + 'static,
) {
    if control::main_shell(cx).is_some() {
        return in_open_window(act, cx);
    }
    reopen_main_window(cx, move |opened, cx| match opened {
        Ok(()) => in_open_window(act, cx),
        Err(error) => log::error!("couldn't open the window again: {error:#}"),
    });
}

fn in_open_window(
    act: impl FnOnce(&mut shell::Shell, &mut Window, &mut Context<shell::Shell>),
    cx: &mut App,
) {
    if let Some(main) = control::main_shell(cx) {
        in_window(main, act, cx);
    }
}

/// Has `act` act on `shell`, the shell of `window`.
fn in_window(
    (window, shell): (gpui_kit::AnyWindowHandle, gpui_kit::Entity<shell::Shell>),
    act: impl FnOnce(&mut shell::Shell, &mut Window, &mut Context<shell::Shell>),
    cx: &mut App,
) {
    let acted = window.update(cx, |_, window, cx| {
        shell.update(cx, |shell, cx| act(shell, window, cx));
    });
    if let Err(error) = acted {
        log::error!("couldn't reach the window: {error:#}");
    }
}

/// The app's window, bringing back what `kept` holds: most of the screen, so the sidebar and the
/// tab beside it have room.
fn open_main_window(cx: &mut App, kept: shell::KeptWindow) -> gpui_kit::Result<()> {
    let bounds = main_bounds(cx);
    let shared = cx.new(|cx| shell::Shared::new(kept, cx));
    shell::open_main_window(shared, bounds, cx)?;
    Ok(())
}

/// Where the main window opens: most of the main screen, centred.
fn main_bounds(cx: &App) -> WindowBounds {
    let screen = cx
        .primary_display()
        .map_or(size(px(1440.), px(900.)), |display| {
            display.visible_bounds().size
        });
    let window = size(
        (screen.width * 0.9).min(px(1920.)),
        (screen.height * 0.9).min(px(1200.)),
    );
    WindowBounds::centered(None, window, cx)
}

/// The commands this executable runs instead of the app: the app's own, and those a host runs
/// with no window, which `koyo_host::Command` runs as the headless host's executable does,
/// told this install has the app, whose gateway updates this Mac with the app's own updater.
/// Each of those works on the data folder, so a former one is moved to Koyo's first
/// (`former_name`), as the app's own start does.
fn run_subcommand() -> Option<ExitCode> {
    let mut args = std::env::args().skip(1);
    let word = args.next()?;
    match word.as_str() {
        "app" => Some(koyo_app_api::cli_main(args)),
        accounts::ANTIGRAVITY_STATUSLINE => {
            Some(blocking::at_launch("antigravity statusline", |may| {
                former_name::move_data(may);
                accounts::antigravity_statusline_main(may)
            }))
        }
        updates::INSTALL_UPDATE => Some(blocking::at_launch("the update's installer", |may| {
            koyo_host::logs::init(env!("CARGO_PKG_VERSION"));
            updates::main(args, may)
        })),
        word => {
            let command = koyo_host::Command::named(word)?;
            blocking::at_launch("the data folder's move", former_name::move_data);
            let updater: Box<dyn koyo_host::Updater> = Box::new(updates::MacHost);
            Some(command.run(args, env!("CARGO_PKG_VERSION"), true, Some(updater)))
        }
    }
}

fn main() -> ExitCode {
    if let Some(code) = run_subcommand() {
        return code;
    }
    blocking::at_launch("the folders' moves", |may| {
        #[cfg(target_os = "macos")]
        // SAFETY: no other thread has run yet; this runs before logging, settings, or engine load.
        unsafe {
            native::bundle_env::apply_if_inherited_release(may);
        }
        former_name::move_logs(may);
        koyo_host::logs::init(env!("CARGO_PKG_VERSION"));
        former_name::move_data(may);
        settings::work_in_data_folder(may);
    });
    #[cfg(feature = "visual-check")]
    if let Some(code) = visual::run_named() {
        return code;
    }
    let engine = blocking::at_launch("the browser engine's load", |may| {
        // SAFETY: no other thread has run yet: what ran before starts none, and the first,
        // the main thread's watch, starts below.
        unsafe { browser::engine::load(may) }
    });
    #[cfg(target_os = "macos")]
    stall::watch_main();
    let app = gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets);
    app.on_reopen(|cx| {
        if control::main_shell(cx).is_none() {
            reopen_main_window(cx, |opened, _| {
                if let Err(error) = opened {
                    log::error!("couldn't open the window again: {error:#}");
                }
            });
        }
    });
    let (handed, links) = links::handed();
    app.on_open_urls(move |urls| handed.take(urls));
    app.run(move |cx| launch(links, engine, cx));
    ExitCode::SUCCESS
}

/// What the app does once it runs: it keeps the browser engine loaded as it started for the host
/// to start on, sets itself up and opens its window, reading what it kept on the main thread,
/// timed (`blocking::at_launch`), and then opens the links macOS handed it, the one it was started
/// for among them.
fn launch(links: links::Links, engine: browser::engine::LoadedEngine, cx: &mut App) {
    cx.set_global(engine);
    let has_editor = blocking::at_launch("the launch", |may| {
        let naming = init(cx, may);
        cx.on_action(|_: &updates::CheckForUpdates, cx| cx.defer(check_for_updates));
        cx.set_menus(bar());
        control::start(cx);
        let kept = shell::KeptWindow::read(&naming, may);
        let has_editor = kept.has_editor();
        history::read_icons(&kept.addresses(), may, cx);
        #[expect(clippy::expect_used, reason = "with no window there's no app to run")]
        open_main_window(cx, kept).expect("failed to open window");
        has_editor
    });
    links::open_as_they_come(links, open_handed_pages, cx);
    hear_notification_clicks(cx);
    settings_view::remote_access::follow(cx);
    login_shell::warm(cx);
    if has_editor {
        browser::editor::warm(cx);
    }
    #[cfg(all(target_os = "macos", debug_assertions, not(test)))]
    browser::native::probe::start(cx);
}

#[cfg(test)]
mod tests;
