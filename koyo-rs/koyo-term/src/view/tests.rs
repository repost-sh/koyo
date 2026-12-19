//! The cursor's blink, which only a view with the keyboard in the window in front draws: in a
//! window behind another app's its cursor holds still, drawn, until the window's back in front.
//! The title the daemon says, which retitles the terminal however the view is drawn. And a
//! host's terminal through a connection lost and made again, or a host that's behind.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, TestAppContext, VisualTestContext, font, px,
};
use koyo_frame::{Behind, Side};
use koyo_term_control::{Colors, DaemonCommand, EventKind, Handle, NameFrom, OwnDaemon, TermDir};
use koyo_term_engine::{Engine, Frame, Size};

use super::{BLINK, Source, TerminalEvent, TerminalView};
use crate::glyphs::Look;
use koyo_term_session::client::TermClient;
use koyo_term_session::test_host::Host;
use koyo_term_session::vt::Update;

/// The time between two frames of a 60 Hz display.
const FRAME: Duration = Duration::from_micros(16_667);

fn look() -> Look {
    Look {
        font: font("Menlo"),
        font_size: px(13.),
        line_height: koyo_term_look::LINE_HEIGHT,
        padding: px(4.),
        colors: Colors {
            foreground: [220; 3],
            background: [20; 3],
            cursor: [255; 3],
            cursor_text: [20; 3],
            selection_background: [60, 90, 140],
            selection_foreground: [220; 3],
            accent: [230, 180, 80],
            palette: [[128; 3]; 16],
        },
    }
}

/// A screen with nothing on it but a blinking block cursor, as a program that asks for one
/// (`DECSCUSR` 1) has it.
fn screen() -> Frame {
    let size = Size {
        cols: 80,
        rows: 24,
        cell_width_px: 0,
        cell_height_px: 0,
    };
    let mut engine = Engine::new(size, 0).unwrap();
    engine.write(b"\x1b[1 q");
    let frame = engine.frame().unwrap();
    assert!(
        frame
            .cursor
            .is_some_and(|cursor| cursor.visible() && cursor.blinking())
    );
    frame
}

/// A view showing that screen, with the keyboard, in a window of its own. Its daemon never
/// starts, so it's never attached and the screen is all it shows.
fn view_with_the_keyboard(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<TerminalView>) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/test-term-view");
    let own = crate::OwnTerminals::new(
        OwnDaemon::new(TermDir::at(dir), DaemonCommand::binary("koyo")),
        "0",
    );
    own.shutdown().unwrap();
    let client = own.client;
    let source = Source::Existing {
        handle: Handle::generate(),
        name: "zsh".into(),
        name_from: NameFrom::Made,
    };
    let shown = cx.add_window(|_, cx| TerminalView::new(client, source, look(), cx));
    let view = shown.root(cx).unwrap();
    let window = shown.into();
    view.update(cx, |view, cx| {
        view.frame = Some(Arc::new(screen()));
        cx.notify();
    });
    cx.run_until_parked();
    (cx.update_window(window, |_, window, cx| {
        view.read(cx).focus.clone().focus(window, cx);
    }))
    .unwrap();
    cx.run_until_parked();
    (window, view)
}

fn in_front(window: AnyWindowHandle, front: bool, cx: &mut TestAppContext) {
    if front {
        (cx.update_window(window, |_, window, _| window.activate_window())).unwrap();
    } else {
        VisualTestContext::from_window(window, cx).deactivate_window();
    }
    cx.run_until_parked();
}

/// How many frames `window` draws while the clock passes by `time`, a display frame at a time.
fn frames_over(window: AnyWindowHandle, time: Duration, cx: &mut TestAppContext) -> u64 {
    (cx.update_window(window, |_, window, _| window.reset_layout_stats())).unwrap();
    let mut passed = Duration::ZERO;
    while passed < time {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        passed += FRAME;
    }
    (cx.update_window(window, |_, window, _| window.layout_stats().frames)).unwrap()
}

fn cursor_drawn(view: &Entity<TerminalView>, cx: &TestAppContext) -> bool {
    view.read_with(cx, |view, _| view.cursor_on)
}

#[gpui_kit::test]
fn the_cursor_blinks_only_in_the_window_in_front_and_holds_still_drawn_behind(
    cx: &mut TestAppContext,
) {
    let (window, view) = view_with_the_keyboard(cx);
    let two_seconds = Duration::from_secs(2);
    let blinks = u64::try_from(two_seconds.as_millis() / BLINK.as_millis()).unwrap();

    in_front(window, true, cx);
    assert_eq!(
        frames_over(window, two_seconds, cx),
        blinks,
        "it blinks in front"
    );

    in_front(window, false, cx);
    assert!(cursor_drawn(&view, cx), "behind, its cursor is drawn");
    assert_eq!(frames_over(window, two_seconds, cx), 0, "and holds still");

    in_front(window, true, cx);
    assert!(
        cursor_drawn(&view, cx),
        "back in front, its cursor shows at once"
    );
    assert_eq!(
        frames_over(window, two_seconds, cx),
        blinks,
        "and blinks again"
    );
}

/// A view out of sight makes no frames to read a new title from, so the daemon's word of one
/// retitles the terminal; its word of the same title again, as a program that sets its title
/// over and over has it, says nothing.
#[gpui_kit::test]
fn the_daemons_word_of_a_new_title_retitles_the_terminal(cx: &mut TestAppContext) {
    let (_, view) = view_with_the_keyboard(cx);
    let titles = Rc::new(RefCell::new(Vec::new()));
    let heard = Rc::clone(&titles);
    let _listening = cx.update(|cx| {
        cx.subscribe(&view, move |_, event, _| {
            if let TerminalEvent::Title(title) = event {
                heard.borrow_mut().push(title.clone());
            }
        })
    });

    let say = |title: &str, cx: &mut TestAppContext| {
        let said = EventKind::Title {
            title: title.into(),
        };
        view.update(cx, |view, cx| view.on_update(Update::Event(Box::new(said)), cx));
    };
    say("vim notes.md", cx);
    assert_eq!(*titles.borrow(), ["vim notes.md"]);
    say("vim notes.md", cx);
    say("vim notes.md", cx);
    assert_eq!(*titles.borrow(), ["vim notes.md"], "the same title said again");
    say("vim todo.md", cx);
    assert_eq!(*titles.borrow(), ["vim notes.md", "vim todo.md"]);
}

/// How long what a view waits for from its host may take.
const PATIENCE: Duration = Duration::from_secs(10);

/// A view of terminal `handle` of the host `client` reaches, drawn in a window of its own,
/// which attaches it. Its host and its VT thread run outside the scheduler, which parks until
/// they wake it.
fn host_view(
    client: Arc<TermClient>,
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<TerminalView>) {
    cx.executor().allow_parking();
    let source = Source::Existing {
        handle: Handle::generate(),
        name: "zsh".into(),
        name_from: NameFrom::Made,
    };
    let shown = cx.add_window(|_, cx| TerminalView::new(client, source, look(), cx));
    let view = shown.root(cx).unwrap();
    cx.run_until_parked();
    (shown.into(), view)
}

/// Lets the view take in what its threads and its host send, looking again each time it
/// changes, until `holds` says it has.
async fn until(
    view: &Entity<TerminalView>,
    holds: impl Fn(&TerminalView) -> bool,
    cx: &mut TestAppContext,
) {
    let mut changes = cx.notifications(view);
    while !view.read_with(cx, |view, _| holds(view)) {
        changes.next().await.expect("the view is gone");
    }
}

/// A host that goes away leaves the view showing its terminal as it was; once anything
/// connects to the host again, the view attaches again from where it was, and the output
/// carries on from there.
#[gpui_kit::test]
async fn a_view_that_loses_its_host_carries_on_from_where_it_was(cx: &mut TestAppContext) {
    let (host, attaches) = Host::new("hello");
    let client = TermClient::over(host.connector(), "1.0.0");
    let (_, view) = host_view(Arc::clone(&client), cx);
    assert_eq!(
        attaches.recv_timeout(PATIENCE),
        Ok(None),
        "the first attach"
    );
    until(&view, |view| view.text().contains("hello"), cx).await;

    host.set_up(false);
    host.cut();
    until(&view, TerminalView::is_offline, cx).await;
    assert!(view.read_with(cx, |view, _| view.text().contains("hello")));
    assert!(attaches.try_recv().is_err(), "attached with no host");

    host.print(" again");
    host.set_up(true);
    client.reach().unwrap();
    cx.run_until_parked();
    assert_eq!(
        attaches.recv_timeout(PATIENCE),
        Ok(Some(5)),
        "from where it was"
    );
    until(&view, |view| view.text().contains("hello again"), cx).await;
    assert!(!view.read_with(cx, |view, _| view.is_offline()));
}

/// A terminal whose program ended with its host's daemon, as a restart ends it, leaves the view
/// showing it as it last was, with nothing said over it: the terminal's bar says it ended. Once
/// the daemon says it runs again, the view attaches to it afresh, as its output starts over.
#[gpui_kit::test]
async fn a_view_whose_terminal_ended_with_its_daemon_follows_it_run_again(
    cx: &mut TestAppContext,
) {
    let (host, attaches) = Host::new("hello");
    let client = TermClient::over(host.connector(), "1.0.0");
    let (_, view) = host_view(Arc::clone(&client), cx);
    assert_eq!(attaches.recv_timeout(PATIENCE), Ok(None), "the first attach");
    until(&view, |view| view.text().contains("hello"), cx).await;

    host.set_up(false);
    host.cut();
    until(&view, TerminalView::is_offline, cx).await;
    host.end();
    host.set_up(true);
    client.reach().unwrap();
    cx.run_until_parked();
    assert_eq!(attaches.recv_timeout(PATIENCE), Ok(Some(5)), "refused, the program ended");
    let answered = |view: &TerminalView| {
        !matches!(
            view.link,
            super::Link::Offline { .. } | super::Link::Attaching { .. } | super::Link::Waiting
        )
    };
    until(&view, answered, cx).await;
    assert_eq!(view.read_with(cx, |view, _| view.notice()), None);
    assert!(view.read_with(cx, |view, _| view.text().contains("hello")), "as it last was");

    let handle = view.read_with(cx, |view, _| view.handle().cloned()).unwrap();
    let mut heard = client.subscribe();
    host.run_again(&handle, "again");
    heard.next().await.expect("the client hears it opened, as the view does");
    cx.run_until_parked();
    assert_eq!(attaches.recv_timeout(PATIENCE), Ok(None), "afresh");
    until(&view, |view| view.text().contains("again"), cx).await;
}

/// The notice of a host that can't be reached is a strip above the terminal, which the grid
/// lies below: what the terminal shows stays in sight, none of it under the notice.
#[gpui_kit::test]
async fn the_notice_of_a_host_away_lies_above_the_grid_and_covers_none_of_it(
    cx: &mut TestAppContext,
) {
    let (host, attaches) = Host::new("hello");
    let client = TermClient::over(host.connector(), "1.0.0");
    let (window, view) = host_view(Arc::clone(&client), cx);
    assert_eq!(attaches.recv_timeout(PATIENCE), Ok(None));
    until(&view, |view| view.text().contains("hello"), cx).await;
    host.set_up(false);
    host.cut();
    until(&view, TerminalView::is_offline, cx).await;
    let said = "Can't reach Studio. Offline";
    view.update(cx, |view, cx| view.set_unreached(Some(said.into()), cx));
    (cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))).unwrap();
    cx.run_until_parked();

    let notice = VisualTestContext::from_window(window, cx).debug_bounds("terminal-notice");
    let notice = notice.expect("the notice is drawn");
    let grid = view.read_with(cx, |view, _| {
        let first = view.cell_bounds(0, 0)?;
        let (cols, rows) = view.grid_size()?;
        let whole = gpui_kit::size(first.size.width * f32::from(cols), first.size.height * f32::from(rows));
        Some(gpui_kit::Bounds::new(first.origin, whole))
    });
    let grid = grid.expect("the grid is laid out");
    assert!(!notice.intersects(&grid), "the notice at {notice:?} covers the grid at {grid:?}");
    assert!(notice.bottom() <= grid.top(), "the notice lies above the grid");
    assert!(view.read_with(cx, |view, _| view.text().contains("hello")), "its last frame shows");
    assert_eq!(view.read_with(cx, |view, _| view.notice()), Some(said.into()));
}

/// A host that lacks the calls this side makes can't serve the view, which says what the host
/// needs and tells whoever shows it.
#[gpui_kit::test]
fn a_view_of_a_host_behind_says_what_the_host_needs(cx: &mut TestAppContext) {
    let (host, _) = Host::new("");
    host.behind();
    let client = TermClient::over(host.connector(), "1.0.0");
    let source = Source::Existing {
        handle: Handle::generate(),
        name: "zsh".into(),
        name_from: NameFrom::Made,
    };
    let shown = cx.add_window(|_, cx| TerminalView::new(client, source, look(), cx));
    let view = shown.root(cx).unwrap();
    let told = Rc::new(RefCell::new(Vec::new()));
    let heard = Rc::clone(&told);
    let _listening = cx.update(|cx| {
        cx.subscribe(&view, move |_, event, _| {
            if let TerminalEvent::Behind(behind) = event {
                heard.borrow_mut().push(behind.clone());
            }
        })
    });
    cx.run_until_parked();
    let needs = Behind {
        side: Side::Host,
        needs: "1.0.0".into(),
    };
    assert_eq!(*told.borrow(), std::slice::from_ref(&needs));
    assert!(view.read_with(cx, |view, _| {
        matches!(&view.link, super::Link::Mismatch(Some(said)) if *said == needs)
    }));
}

/// An unfocused terminal attaches without claiming lead; focusing it, clicking it while already
/// focused, or returning to its window claims lead, while reconnecting unfocused does not.
#[gpui_kit::test]
async fn focus_click_and_window_return_claim_lead_while_unfocused_attach_and_reconnect_do_not(
    cx: &mut TestAppContext,
) {
    let (host, attaches) = Host::new("hello");
    let attach_leads = host.attach_leads();
    let leads = host.leads();
    let client = TermClient::over(host.connector(), "1.0.0");
    let (window, view) = host_view(Arc::clone(&client), cx);
    let handle = view.read_with(cx, |view, _| view.handle().cloned()).unwrap();
    assert_eq!(attaches.recv_timeout(PATIENCE), Ok(None));
    assert_eq!(attach_leads.recv_timeout(PATIENCE), Ok(false), "unfocused attach doesn't lead");
    until(&view, |view| view.text().contains("hello"), cx).await;
    assert!(leads.try_recv().is_err(), "no lead while unfocused");

    in_front(window, true, cx);
    (cx.update_window(window, |_, window, cx| {
        view.read(cx).focus.clone().focus(window, cx);
    }))
    .unwrap();
    cx.run_until_parked();
    assert_eq!(leads.recv_timeout(PATIENCE), Ok(handle.clone()), "focus claims lead");

    let click_at = view
        .read_with(cx, |view, _| view.cell_bounds(0, 0).map(|bounds| bounds.center()))
        .expect("the grid is laid out");
    VisualTestContext::from_window(window, cx).simulate_click(click_at, gpui_kit::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        leads.recv_timeout(PATIENCE),
        Ok(handle.clone()),
        "clicking an already-focused view reclaims lead"
    );

    in_front(window, false, cx);
    assert!(leads.try_recv().is_err(), "blurring doesn't claim lead");
    in_front(window, true, cx);
    assert_eq!(
        leads.recv_timeout(PATIENCE),
        Ok(handle),
        "returning to the window claims lead for the focused terminal"
    );

    in_front(window, false, cx);
    host.set_up(false);
    host.cut();
    until(&view, TerminalView::is_offline, cx).await;
    host.set_up(true);
    client.reach().unwrap();
    cx.run_until_parked();
    assert_eq!(attaches.recv_timeout(PATIENCE), Ok(Some(5)));
    assert_eq!(
        attach_leads.recv_timeout(PATIENCE),
        Ok(false),
        "reconnecting while unfocused doesn't steal lead"
    );
}
