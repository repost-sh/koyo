//! A page's sight as its views come to the app's window and leave it: hidden once as it leaves,
//! not visible again on its way out; visible as a pane draws it, for the first time or again;
//! and, out of the window, on screen for the engine while an agent uses it. (A page shown in a
//! window macOS has covered turns visible after Chromium's own second, `docs/native-pages.md` 5;
//! one shown in a window the person sees, at once.) A page shown says once a frame of it is on
//! screen (`HostEvent::Presented`), and its view in a pane shows nothing until then.

use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use koyo_browser_ipc::client::{Connection, Incoming};
use koyo_browser_ipc::{AppRequest, HostEvent};
use serde_json::{Value, json};

use crate::asking::{cdp, evaluate, kept, until};
use crate::inside::{PAGE, ask_to_open, open, open_as, open_at, wait};
use crate::pump::idle;
use crate::window::{self, Looks};

/// Has the page keep each visibility it changes to.
const CHANGES: &str = "window.changes = []; document.addEventListener('visibilitychange', () => { \
    window.changes.push(document.visibilityState); });";

/// What the page is now.
const STATE: &str = "document.visibilityState";

/// Longer than Chromium waits before it takes a page in a covered window to be covered.
const SETTLED: Duration = Duration::from_secs(2);

/// How long a page's view fades in over here, in milliseconds: long enough that it still is
/// when a test looks.
const FADE_MS: u32 = 10_000;

/// A page to drive: a button in its top left counting presses and clicks.
const DRIVEN: &str = "data:text/html,<title>driven</title><body style='margin:0'>\
    <button style='position:fixed;left:0;top:0;width:200px;height:100px' \
    onmousedown='window.downs=(window.downs||0)+1' \
    onclick='window.clicks=(window.clicks||0)+1'>go</button>";

/// The page shown in the app's window, then left as Koyo leaves a tab: the next tab's page put
/// in its place over it, its pane let go while the host still has it on screen, then the page
/// told hidden. Put back, it's visible again and draws, no agent using it. It turns hidden once,
/// and visible once.
pub fn left(host: &mut Connection, incoming: &Receiver<Incoming>) -> Result<(), String> {
    open(host, incoming)?;
    open_as(host, incoming, 2)?;
    window::within(|| {
        window::show(1)?;
        until(host, incoming, STATE, &json!("visible"))?;
        evaluate(host, incoming, CHANGES)?;
        window::show(2)?;
        idle(Duration::from_millis(300));
        window::leave(1)?;
        kept(host, false)?;
        idle(SETTLED);
        is(&evaluate(host, incoming, "window.changes")?, &json!(["hidden"]), "a page left went")?;
        window::show(1)?;
        until(host, incoming, "window.changes", &json!(["hidden", "visible"]))?;
        draws(host, incoming)?;
        idle(SETTLED);
        is(&evaluate(host, incoming, "window.changes")?, &json!(["hidden", "visible"]), "a page put back went")
    })
}

/// A page no pane has drawn that no agent uses any longer is hidden, and the first time a pane
/// draws it it's visible and draws.
pub fn first_shown(host: &mut Connection, incoming: &Receiver<Incoming>) -> Result<(), String> {
    open(host, incoming)?;
    window::within(|| {
        kept(host, false)?;
        until(host, incoming, STATE, &json!("hidden"))?;
        window::show(1)?;
        until(host, incoming, STATE, &json!("visible"))?;
        draws(host, incoming)
    })
}

/// A page whose tab was left, and is hidden, is on screen for the engine as an agent uses it: a
/// screenshot answers, its frames run and a click lands at once. Left be, it's hidden again.
pub fn driven(host: &mut Connection, incoming: &Receiver<Incoming>) -> Result<(), String> {
    open_at(host, incoming, 1, DRIVEN, "driven")?;
    window::within(|| {
        window::show(1)?;
        kept(host, false)?;
        until(host, incoming, STATE, &json!("visible"))?;
        window::leave(1)?;
        until(host, incoming, STATE, &json!("hidden"))?;
        kept(host, true)?;
        let shot = cdp(host, incoming, "Page.captureScreenshot", json!({ "format": "png" }))?;
        if shot["data"].as_str().is_none_or(str::is_empty) {
            return Err(format!("a screenshot answered {shot}"));
        }
        is(&evaluate(host, incoming, STATE)?, &json!("visible"), "the page an agent uses is")?;
        draws(host, incoming)?;
        let pressed = Instant::now();
        for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
            let event = json!({ "type": kind, "x": 100, "y": 50, "button": "left", "clickCount": 1 });
            cdp(host, incoming, "Input.dispatchMouseEvent", event)?;
        }
        let took = pressed.elapsed();
        let heard = evaluate(host, incoming, "[window.downs, window.clicks]")?;
        eprintln!("a click took {took:?}, heard as {heard}");
        if heard != json!([1, 1]) || took > Duration::from_secs(1) {
            return Err(format!("a click took {took:?}, heard as {heard}"));
        }
        kept(host, false)?;
        until(host, incoming, STATE, &json!("hidden"))
    })
}

/// A page opened says once a frame of it is on screen, as it first shows, in its holder; put in a
/// pane after, it shows there at once, as Chromium shows it nothing new there to wait for.
pub fn opened_presented(host: &mut Connection, incoming: &Receiver<Incoming>) -> Result<(), String> {
    let asked = Instant::now();
    ask_to_open(host, 1, PAGE)?;
    wait(incoming, "a frame of the page opened on screen", presented)?;
    eprintln!("a frame of the page was on screen {:?} after it was asked for", asked.elapsed());
    says_nothing(incoming, Duration::from_secs(1), "a page opened, once a frame of it was on screen,")?;
    window::within(|| {
        let shown = window::show_looking(1)?;
        looks(&shown, &Looks { opacity: 1., fading_in_over: None }, "a page on screen in its holder, put in a pane,")?;
        says_nothing(incoming, Duration::from_secs(1), "a page put in a pane from its holder")
    })
}

/// A page shown before its document has come has nothing to draw: the frame Chromium presents
/// of it is the engine's white, and nothing says a frame of the page is on screen. It's said
/// once the page has painted, once.
pub fn presented_once_painted(host: &mut Connection, incoming: &Receiver<Incoming>) -> Result<(), String> {
    let server = TcpListener::bind("127.0.0.1:0").map_err(|error| format!("a server: {error}"))?;
    let port = server.local_addr().map_err(|error| format!("its port: {error}"))?.port();
    let (answer, answering) = channel::<()>();
    let serving = std::thread::spawn(move || -> std::io::Result<()> {
        loop {
            let (mut stream, _) = server.accept()?;
            let mut asked = [0; 4096];
            let read = stream.read(&mut asked)?;
            if !asked[..read].starts_with(b"GET / ") {
                continue;
            }
            answering.recv().ok();
            let body = "<title>slow</title><body style=\"background: #111\">hi</body>";
            let length = body.len();
            return write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            );
        }
    });
    ask_to_open(host, 1, &format!("http://127.0.0.1:{port}/"))?;
    says_nothing(incoming, SETTLED, "a page whose document hasn't come")?;
    answer.send(()).map_err(|error| format!("the server went away before it answered: {error}"))?;
    wait(incoming, "a frame of the page on screen once it painted", presented)?;
    match serving.join() {
        Ok(Ok(())) => {}
        Ok(Err(error)) => return Err(format!("the server: {error}")),
        Err(_) => return Err("the server panicked".into()),
    }
    says_nothing(incoming, Duration::from_secs(1), "a page that painted, once a frame of it was on screen,")
}

/// A page left and shown again shows nothing in its pane until a frame of it is on screen, then
/// says so (`HostEvent::Presented`), once, and its view fades in over the length the app gave
/// (`AppRequest::FadeIn`). While hidden, it says nothing.
pub fn presented_again(host: &mut Connection, incoming: &Receiver<Incoming>) -> Result<(), String> {
    open(host, incoming)?;
    (host.send(&AppRequest::FadeIn { ms: FADE_MS })).map_err(|error| format!("fade in: {error}"))?;
    window::within(|| {
        window::show(1)?;
        until(host, incoming, STATE, &json!("visible"))?;
        window::leave(1)?;
        kept(host, false)?;
        until(host, incoming, STATE, &json!("hidden"))?;
        says_nothing(incoming, Duration::from_millis(500), "a page hidden")?;
        let shown = Instant::now();
        let put = window::show_looking(1)?;
        looks(&put, &Looks { opacity: 0., fading_in_over: None }, "a page shown again, as it's put in its pane,")?;
        wait(incoming, "a frame of the page shown again on screen", presented)?;
        eprintln!("a frame of the page was on screen {:?} after it was shown again", shown.elapsed());
        let fading = Looks { opacity: 1., fading_in_over: Some(f64::from(FADE_MS) / 1000.) };
        looks(&window::looks(1)?, &fading, "once a frame of it is on screen, the page")?;
        says_nothing(incoming, Duration::from_secs(1), "a page shown again, once a frame of it was on screen,")?;
        is(&evaluate(host, incoming, STATE)?, &json!("visible"), "the page that said it is")
    })
}

/// A page shown and hidden again before a frame of it can come on screen says nothing of that
/// showing; shown again, it says once of the next.
pub fn hidden_before_presented(host: &mut Connection, incoming: &Receiver<Incoming>) -> Result<(), String> {
    open(host, incoming)?;
    window::within(|| {
        window::show(1)?;
        until(host, incoming, STATE, &json!("visible"))?;
        window::leave(1)?;
        kept(host, false)?;
        until(host, incoming, STATE, &json!("hidden"))?;
        evaluate(host, incoming, CHANGES)?;
        window::glimpse(1)?;
        says_nothing(incoming, SETTLED, "a page shown and hidden again at once")?;
        let changes = evaluate(host, incoming, "window.changes")?;
        is(&changes, &json!(["visible", "hidden"]), "a page shown and hidden again at once went")?;
        window::show(1)?;
        wait(incoming, "a frame of the page shown again on screen", presented)?;
        says_nothing(incoming, Duration::from_secs(1), "a page shown again, once a frame of it was on screen,")
    })
}

/// Whether `event` says a frame of pane 1's page is on screen.
fn presented(event: &HostEvent) -> Option<()> {
    matches!(event, HostEvent::Presented { pane: 1 }).then_some(())
}

/// Nothing comes from the engine for `quiet` that says a frame of pane 1's page is on screen.
fn says_nothing(incoming: &Receiver<Incoming>, quiet: Duration, what: &str) -> Result<(), String> {
    let deadline = Instant::now() + quiet;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match incoming.recv_timeout(left) {
            Ok(Incoming::Event(HostEvent::Presented { pane: 1 })) => {
                return Err(format!("{what} said a frame of it was on screen"));
            }
            Ok(Incoming::Closed) => return Err(format!("the engine went away as {what} was watched")),
            Ok(Incoming::Event(_)) => {}
            Err(_) => break,
        }
    }
    Ok(())
}

fn looks(now: &Looks, wanted: &Looks, what: &str) -> Result<(), String> {
    if now == wanted { Ok(()) } else { Err(format!("{what} looks {now:?}, not {wanted:?}")) }
}

/// The page draws two animation frames, as one on screen does; hidden, it draws none.
fn draws(host: &mut Connection, incoming: &Receiver<Incoming>) -> Result<(), String> {
    let two = "new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))";
    evaluate(host, incoming, two).map(|_| ()).map_err(|error| format!("the page drew no frames: {error}"))
}

fn is(now: &Value, wanted: &Value, what: &str) -> Result<(), String> {
    if now == wanted { Ok(()) } else { Err(format!("{what} {now}, not {wanted}")) }
}
