//! A test, run inside its app: the engine's framework is loaded first, on the main thread, then
//! `NSApp` runs the main thread's loop while another thread starts the engine in this process,
//! as Koyo loads and starts it (`koyo/src/browser/native`), opens a page, has it do what the test
//! is of, and stops the engine as Koyo does as it quits.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use koyo_browser_host::embedded::{self, DataFolder};
use koyo_browser_ipc::client::{Connection, Embedded, Incoming, Launch};
use koyo_browser_ipc::{AppRequest, HostEvent, PaneId, Viewport};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObjectProtocol};
use objc2::{ClassType, MainThreadMarker, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSEvent, NSEventModifierFlags, NSEventType,
};
use objc2_foundation::NSPoint;

use crate::asking::evaluate;

define_class!(
    /// The test app's `NSApp`, of a class of its own as Koyo's is of GPUI's, which the engine
    /// gives what Chromium asks of it (`embedded/nsapp.rs`). It never comes forward.
    #[unsafe(super(NSApplication))]
    #[name = "KoyoEngineTestApplication"]
    struct TestApplication;

    impl TestApplication {
        #[unsafe(method(activateIgnoringOtherApps:))]
        fn activate_ignoring_other_apps(&self, _ignoring: Bool) {}

        #[unsafe(method(activate))]
        fn activate(&self) {}
    }

    unsafe impl NSObjectProtocol for TestApplication {}
);

/// A page that says when it has loaded.
pub const PAGE: &str = "data:text/html,<title>embedded</title><body>hi</body>";

/// How many animation frames the page gets in half a second.
const FRAMES: &str = "new Promise(done => { let frames = 0; \
    const count = () => { frames += 1; requestAnimationFrame(count); }; \
    requestAnimationFrame(count); setTimeout(() => done(frames), 500); })";

/// How long the engine may take to do what the test waits for.
const PATIENCE: Duration = Duration::from_secs(30);

/// What a test has the page do once it's open, from the thread that drives the engine.
type Step = fn(&mut Connection, &Receiver<Incoming>) -> Result<(), String>;

/// The tests, by name, each with whose data folder the engine's root is in and what it has the
/// page do.
pub const TESTS: [(&str, DataFolder, Step); 18] = [
    (
        "a_page_loads_and_draws_in_the_engine_started_in_this_process",
        DataFolder::Other,
        load_and_draw,
    ),
    (
        "an_idle_page_on_screen_leaves_the_main_thread_asleep",
        DataFolder::Other,
        crate::pump::idle_on_screen,
    ),
    (
        "work_chromium_puts_off_runs_once_it_is_due",
        DataFolder::Other,
        crate::pump::put_off,
    ),
    (
        "work_put_off_late_in_an_idle_turn_runs_once_it_is_due",
        DataFolder::Other,
        crate::pump::put_off_late_in_a_turn,
    ),
    (
        "a_bubble_goes_with_its_page_out_of_the_app_window_and_back",
        DataFolder::Other,
        crate::bubbles::leave_and_return,
    ),
    (
        "a_page_leaving_the_app_window_turns_hidden_once_and_put_back_visible_once",
        DataFolder::Other,
        crate::sight::left,
    ),
    (
        "a_page_opened_out_of_sight_is_visible_once_shown",
        DataFolder::Other,
        crate::sight::first_shown,
    ),
    (
        "an_agent_drives_a_page_whose_tab_was_left",
        DataFolder::Other,
        crate::sight::driven,
    ),
    (
        "a_page_opened_says_once_a_frame_of_it_is_on_screen_and_shows_in_a_pane_at_once",
        DataFolder::Other,
        crate::sight::opened_presented,
    ),
    (
        "a_page_whose_document_has_not_come_is_not_on_screen_until_it_paints",
        DataFolder::Other,
        crate::sight::presented_once_painted,
    ),
    (
        "a_page_shown_again_shows_nothing_until_a_frame_of_it_is_on_screen_then_says_so_once_and_fades_in",
        DataFolder::Other,
        crate::sight::presented_again,
    ),
    (
        "a_page_hidden_again_before_a_frame_of_it_is_on_screen_says_nothing_of_that_showing",
        DataFolder::Other,
        crate::sight::hidden_before_presented,
    ),
    (
        "a_page_a_pane_draws_says_its_canvas",
        DataFolder::Other,
        crate::looking::canvas,
    ),
    (
        "zooming_lays_the_page_a_pane_draws_out_afresh",
        DataFolder::Other,
        crate::looking::zoom,
    ),
    (
        "a_download_ending_opens_no_window_of_chromes",
        DataFolder::Other,
        crate::downloads::no_bubble,
    ),
    (
        "a_page_playing_and_hidden_says_each_change_once_in_the_log",
        DataFolder::Other,
        crate::heard::each_change_once,
    ),
    (
        "the_engine_on_koyos_own_data_folder_keeps_the_key_its_profiles_were_saved_under",
        DataFolder::Own,
        crate::keychain::own_folder,
    ),
    (
        "the_engine_on_another_data_folder_keeps_chromiums_protection_of_that_key",
        DataFolder::Other,
        crate::keychain::another_folder,
    ),
];

/// Runs the test `test` with its profiles in `scratch`, on the main thread: how it ended.
pub fn run(scratch: &Path, test: &str) -> ExitCode {
    if MainThreadMarker::new().is_none() {
        eprintln!("the engine test runs on the main thread");
        return ExitCode::FAILURE;
    }
    let Some(&(_, data_folder, step)) = TESTS.iter().find(|(name, ..)| *name == test) else {
        eprintln!("no engine test {test}");
        return ExitCode::FAILURE;
    };
    // SAFETY: the test's app is the process, which has run no thread but this one yet.
    let loaded = engine().and_then(|engine| unsafe { embedded::load(engine) });
    let loaded = match loaded {
        Ok(loaded) => loaded,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::FAILURE;
        }
    };
    // SAFETY: `sharedApplication` makes `NSApp` of the class it's sent to, on the main thread.
    let app: Retained<NSApplication> =
        unsafe { msg_send![TestApplication::class(), sharedApplication] };
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let (told, outcome) = mpsc::channel();
    let scratch = scratch.to_owned();
    let driving = std::thread::Builder::new()
        .name("engine-test".into())
        .spawn(move || {
            let _ = told.send(drive(&scratch, (loaded, data_folder), step));
            quit();
        });
    if let Err(error) = driving {
        eprintln!("no thread to drive the engine from: {error}");
        return ExitCode::FAILURE;
    }
    app.run();
    match outcome.try_recv() {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(why)) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("the app stopped before the test said how it ended: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The engine this app holds, as Koyo holds it.
pub fn engine() -> Result<PathBuf, String> {
    let this = std::env::current_exe().map_err(|error| error.to_string())?;
    let contents = this.ancestors().nth(2).ok_or("the test isn't in an app")?;
    Ok(contents.join("Frameworks/Koyo Browser Host.app"))
}

/// Starts the engine `loaded` in this process on a root in `data_folder`, has its page do `step`,
/// and stops it.
fn drive(
    scratch: &Path,
    (loaded, data_folder): (embedded::Loaded, DataFolder),
    step: Step,
) -> Result<(), String> {
    let launch = Launch {
        executable: loaded.host(),
        profiles: scratch.join("profiles"),
        passkeys: false,
    };
    let (sink, incoming) = mpsc::channel();
    let sink = move |message| sink.send(message).err().map(|unsent| unsent.0);
    let profiles = launch.profiles.clone();
    let embedded = Embedded {
        start: Box::new(move |stream, token, clock| {
            embedded::start(embedded::Start {
                stream,
                token,
                clock,
                profiles,
                data_folder,
                engine: loaded,
            });
        }),
        finish: Box::new(embedded::finish),
    };
    let began = Instant::now();
    let mut host = Connection::start_embedded(&launch, embedded, sink)
        .map_err(|error| format!("the engine didn't start in this process: {error}"))?;
    eprintln!(
        "the engine started in this process in {:?}",
        began.elapsed()
    );
    let shown = step(&mut host, &incoming);
    let stopped = stop(host);
    shown?;
    eprintln!("the engine stopped in {:?}", stopped?);
    Ok(())
}

/// Opens the page as pane 1 and waits for it to load.
pub fn open(host: &mut Connection, incoming: &Receiver<Incoming>) -> Result<(), String> {
    open_as(host, incoming, 1)
}

/// Opens the page as `pane` and waits for it to load.
pub fn open_as(host: &mut Connection, incoming: &Receiver<Incoming>, pane: PaneId) -> Result<(), String> {
    open_at(host, incoming, pane, PAGE, "embedded")
}

/// Opens the page at `url`, of the title `title`, as `pane` and waits for it to load.
pub fn open_at(
    host: &mut Connection,
    incoming: &Receiver<Incoming>,
    pane: PaneId,
    url: &str,
    title: &str,
) -> Result<(), String> {
    let asked = Instant::now();
    ask_to_open(host, pane, url)?;
    wait(incoming, "the page to load", |event| {
        let loaded = matches!(event, HostEvent::Page { pane: loading, state }
            if *loading == pane && state.title == title && !state.loading);
        loaded.then_some(())
    })?;
    eprintln!(
        "the page loaded {:?} after it was asked for",
        asked.elapsed()
    );
    Ok(())
}

/// Asks the engine to open the page at `url` as `pane`, in a pane's size, and waits for nothing.
pub fn ask_to_open(host: &mut Connection, pane: PaneId, url: &str) -> Result<(), String> {
    let viewport = Viewport {
        width: 400,
        height: 300,
        scale: 1.,
    };
    let open = AppRequest::Open {
        pane,
        url: url.into(),
        viewport,
        profile: "embedded".into(),
    };
    host.send(&open).map_err(|error| format!("open: {error}"))
}

/// Opens the page, and has it count its frames.
fn load_and_draw(host: &mut Connection, incoming: &Receiver<Incoming>) -> Result<(), String> {
    open(host, incoming)?;
    let drawn = evaluate(host, incoming, FRAMES)?;
    let drawn = drawn.as_u64().ok_or_else(|| format!("no count of frames: {drawn}"))?;
    if drawn <= 15 {
        return Err(format!("the page drew {drawn} frames in half a second"));
    }
    eprintln!("the page drew {drawn} frames in half a second");
    Ok(())
}

/// What the engine sends until `want` takes an event, for [`PATIENCE`] at most.
pub fn wait<T>(
    incoming: &Receiver<Incoming>,
    what: &str,
    mut want: impl FnMut(&HostEvent) -> Option<T>,
) -> Result<T, String> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match incoming.recv_timeout(left) {
            Ok(Incoming::Event(HostEvent::Error { pane, message })) => {
                return Err(format!(
                    "waiting for {what}, the engine failed on pane {pane:?}: {message}"
                ));
            }
            Ok(Incoming::Event(event)) => {
                if let Some(found) = want(&event) {
                    return Ok(found);
                }
            }
            Ok(Incoming::Closed) => return Err(format!("the engine went away waiting for {what}")),
            Err(error) => return Err(format!("waiting for {what}: {error}")),
        }
    }
}

/// Stops the engine on the main thread, as Koyo does as it quits: how long it took.
fn stop(host: Connection) -> Result<Duration, String> {
    let began = Instant::now();
    let (done, stopped) = mpsc::channel();
    embedded::on_main(move || {
        host.shutdown(Duration::from_secs(10));
        let _ = done.send(());
    });
    stopped
        .recv_timeout(PATIENCE)
        .map_err(|error| format!("the engine didn't stop: {error}"))?;
    Ok(began.elapsed())
}

/// Ends `NSApp`'s run, from the main thread's loop.
fn quit() {
    embedded::on_main(|| {
        let Some(main) = MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(main);
        app.stop(None);
        let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            NSEventType::ApplicationDefined,
            NSPoint::ZERO,
            NSEventModifierFlags::empty(),
            0.,
            0,
            None,
            0,
            0,
            0,
        );
        if let Some(event) = event {
            app.postEvent_atStart(&event, true);
        }
    });
}
