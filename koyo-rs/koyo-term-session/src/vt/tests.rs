//! The VT thread against the tests' own host, whose attach gives it what it types through: the
//! stream is the test's, so what it sends is the program's output, and what the thread makes of
//! it comes out of the slot.

use std::fmt::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use futures::channel::mpsc::UnboundedReceiver;
use koyo_term_api::client::{Frame, Output, Typist};
use koyo_term_api::{AttachOptions, Handle, Size};

use koyo_term_engine::{Attrs, GridPoint, Rgb, Scroll, SelectUnit};

use super::{Colors, Command, Update, Vt};
use crate::client::{Feed, Stream, TermClient};
use crate::test_host::Host;

/// How long a frame that's due may take to come.
const PATIENCE: Duration = Duration::from_secs(10);
/// How long a frame that isn't due is waited for.
const AWHILE: Duration = Duration::from_millis(300);

/// What the test sends a VT thread as the daemon would: what the view's stream brings, and
/// what the session hears of the terminal.
struct Program {
    frames: Sender<Frame>,
    session: Sender<Stream>,
}

/// A view's feed of the test's own, which `Program` speaks into, and what the thread types
/// through: a terminal of `host`, attached by a client of it, which keeps it attached.
fn fed(host: &Host) -> (Arc<TermClient>, Typist, Program, Feed) {
    let client = TermClient::over(host.connector(), "0");
    let attached = client
        .attach(
            &Handle::generate(),
            AttachOptions::control(Some(Size::cells(80, 24)), None),
        )
        .unwrap();
    let (frames, brought) = crossbeam_channel::unbounded();
    let (session, events) = crossbeam_channel::unbounded();
    let feed = Feed {
        frames: brought,
        events,
        _reading: attached.stream._reading,
        history: attached.stream.history,
    };
    (client, attached.typist, Program { frames, session }, feed)
}

/// The colours a test's terminal is drawn in, none the engine's own.
const COLORS: Colors = Colors {
    foreground: [1, 2, 3],
    background: [26, 27, 28],
    cursor: [4, 5, 6],
    cursor_text: [26, 27, 28],
    selection_background: [7, 8, 9],
    selection_foreground: [1, 2, 3],
    accent: [10, 11, 12],
    palette: [[13, 14, 15]; 16],
};

/// A colour of `COLORS` as a frame says it.
fn rgb([r, g, b]: [u8; 3]) -> Rgb {
    Rgb { r, g, b }
}

fn output(offset: u64, text: &'static str) -> Frame {
    Frame::Output(Output {
        offset,
        bytes: text.into(),
    })
}

/// Whether the thread says what `wanted` looks for within `time`.
fn told(
    updates: &mut UnboundedReceiver<Update>,
    time: Duration,
    wanted: fn(&Update) -> bool,
) -> bool {
    let until = Instant::now() + time;
    while Instant::now() < until {
        match updates.try_recv() {
            Ok(update) if wanted(&update) => return true,
            Ok(_) => {}
            Err(_) => {
                let _ = crossbeam_channel::after(Duration::from_millis(5)).recv();
            }
        }
    }
    false
}

/// Whether the thread says a frame waits in the slot within `time`.
fn framed(updates: &mut UnboundedReceiver<Update>, time: Duration) -> bool {
    told(updates, time, |update| matches!(update, Update::Frame))
}

/// Whether the thread says the terminal must be attached again within `time`.
fn disconnected(updates: &mut UnboundedReceiver<Update>, time: Duration) -> bool {
    told(updates, time, |update| matches!(update, Update::Disconnected))
}

/// Has the thread take in every command sent before this one.
fn settled(vt: &Vt) {
    let (reply, replied) = crossbeam_channel::bounded(1);
    vt.send(Command::Copy(reply));
    replied.recv_timeout(PATIENCE).unwrap();
}

/// The first frame is drawn in the colours the thread started with, before any word about them.
#[test]
fn the_first_frame_is_drawn_in_the_colours_the_thread_started_with() {
    let (said, mut updates) = futures::channel::mpsc::unbounded();
    let (_client, typist, program, feed) = fed(&Host::new("").0);
    let vt = Vt::start("test", typist, feed, COLORS, said).unwrap();

    program.frames.send(output(0, "first")).unwrap();
    assert!(framed(&mut updates, PATIENCE), "a frame of what came");
    let frame = vt.take_frame().unwrap();
    assert_eq!(
        (frame.foreground, frame.background, frame.cursor_color),
        (rgb(COLORS.foreground), rgb(COLORS.background), Some(rgb(COLORS.cursor)))
    );
}

/// Out of sight, the engine takes the program's output in and no frame is made of it; seen
/// again, a frame with all of it goes out at once.
#[test]
fn out_of_sight_output_is_taken_in_and_framed_once_it_is_seen_again() {
    let (said, mut updates) = futures::channel::mpsc::unbounded();
    let (_client, typist, program, feed) = fed(&Host::new("").0);
    let vt = Vt::start("test", typist, feed, COLORS, said).unwrap();

    program.frames.send(output(0, "first")).unwrap();
    assert!(framed(&mut updates, PATIENCE), "a frame of what came in sight");
    assert!(vt.take_frame().unwrap().text().contains("first"));

    vt.send(Command::Seen(false));
    settled(&vt);
    program.frames.send(output(5, "\r\nsecond")).unwrap();
    program.frames.send(output(13, "\r\nthird")).unwrap();
    assert!(!framed(&mut updates, AWHILE), "a frame made out of sight");

    vt.send(Command::Seen(true));
    assert!(framed(&mut updates, PATIENCE), "no frame once it's seen again");
    let text = vt.take_frame().unwrap().text();
    assert!(
        text.contains("first") && text.contains("second") && text.contains("third"),
        "{text:?}"
    );
}

/// A view whose stream ended keeps its thread, and is told once, though its session ended
/// too: attached again, typed into through another session's stream, the output that follows
/// carries on in the same engine from where it was, which is where the view attaches again
/// from.
#[test]
fn attached_again_the_engine_carries_on_from_where_it_was() {
    let (said, mut updates) = futures::channel::mpsc::unbounded();
    let (_client, typist, program, feed) = fed(&Host::new("").0);
    let vt = Vt::start("test", typist, feed, COLORS, said).unwrap();
    assert_eq!(vt.offset(), None, "nothing came yet");

    program.frames.send(output(0, "first")).unwrap();
    assert!(
        framed(&mut updates, PATIENCE),
        "a frame of the first output"
    );
    assert!(vt.take_frame().unwrap().text().contains("first"));
    assert_eq!(vt.offset(), Some(5));
    program.session.send(Stream::Disconnected).unwrap();
    drop(program);
    assert!(
        disconnected(&mut updates, PATIENCE),
        "told its stream ended"
    );
    assert!(
        !disconnected(&mut updates, AWHILE),
        "told twice, by its stream and its session"
    );

    let (_again_client, typist, again, feed) = fed(&Host::new("").0);
    vt.send(Command::Reattach {
        typist,
        stream: feed,
        size: Size::cells(80, 24),
    });
    again.frames.send(output(5, " second")).unwrap();
    assert!(
        framed(&mut updates, PATIENCE),
        "a frame after attaching again"
    );
    let text = vt.take_frame().unwrap().text();
    assert!(text.contains("first second"), "{text:?}");
    assert_eq!(vt.offset(), Some(12));
    assert!(
        !disconnected(&mut updates, AWHILE),
        "told again by the stream before"
    );
}

/// The view's size goes to the daemon on the view's own stream, from its thread.
#[test]
fn the_views_size_goes_on_its_stream() {
    let (host, _) = Host::new("");
    let sizes = host.sizes();
    let (said, _updates) = futures::channel::mpsc::unbounded();
    let (_client, typist, _program, feed) = fed(&host);
    let vt = Vt::start("test", typist, feed, COLORS, said).unwrap();

    vt.send(Command::Resize(Size::cells(100, 30)));
    assert_eq!(sizes.recv_timeout(PATIENCE), Ok(Size::cells(100, 30)));
}

/// Typed at the bottom with nothing selected, as most typing is, nothing the view shows changed:
/// no frame goes out until the program's echo comes, which then goes at once.
#[test]
fn typing_at_the_bottom_frames_only_the_echo() {
    let (said, mut updates) = futures::channel::mpsc::unbounded();
    let (_client, typist, program, feed) = fed(&Host::new("").0);
    let vt = Vt::start("test", typist, feed, COLORS, said).unwrap();
    program.frames.send(output(0, "$ ")).unwrap();
    assert!(framed(&mut updates, PATIENCE), "a frame of the prompt");
    vt.take_frame();

    vt.send(Command::Text("a".into()));
    settled(&vt);
    assert!(!framed(&mut updates, AWHILE), "a frame of nothing new for what was typed");
    program.frames.send(output(2, "a")).unwrap();
    assert!(framed(&mut updates, PATIENCE), "no frame of the echo");
    assert!(vt.take_frame().unwrap().text().contains("$ a"));
}

/// Typed while scrolled back through the history with a selection, the screen comes back to
/// the bottom with nothing selected, in a frame of its own.
#[test]
fn typing_scrolled_back_brings_the_screen_back_to_the_bottom() {
    let (said, mut updates) = futures::channel::mpsc::unbounded();
    let (_client, typist, program, feed) = fed(&Host::new("").0);
    let vt = Vt::start("test", typist, feed, COLORS, said).unwrap();
    let lines = (0..100).fold(String::new(), |mut lines, line| {
        let _ = write!(lines, "line {line}\r\n");
        lines
    });
    program.frames.send(Frame::Output(Output {
        offset: 0,
        bytes: lines.into(),
    }))
    .unwrap();
    assert!(framed(&mut updates, PATIENCE), "a frame of the output");
    assert!(vt.take_frame().unwrap().text().contains("line 99"));

    vt.send(Command::Scroll(Scroll::Rows(-30)));
    assert!(framed(&mut updates, PATIENCE), "no frame of the screen scrolled back");
    let back = vt.take_frame().unwrap();
    assert!(!back.text().contains("line 99"), "{:?}", back.text());
    let at = |col| GridPoint { col, row: 0 };
    vt.send(Command::Select {
        anchor: at(0),
        head: at(5),
        unit: SelectUnit::Cell,
        rectangle: false,
    });
    assert!(framed(&mut updates, PATIENCE), "no frame of the selection");
    vt.take_frame();

    vt.send(Command::Text("x".into()));
    assert!(framed(&mut updates, PATIENCE), "no frame of the screen back at the bottom");
    let bottom = vt.take_frame().unwrap();
    assert!(bottom.text().contains("line 99"), "{:?}", bottom.text());
    let selected = (bottom.rows.iter())
        .flat_map(|row| row.cells.iter())
        .any(|cell| cell.attrs.contains(Attrs::SELECTED));
    assert!(!selected, "the selection stayed");
}
