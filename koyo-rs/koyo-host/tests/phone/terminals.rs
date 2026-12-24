//! A host's terminal through the phone (`docs/terminals.md` 10, D13): opened with the host's
//! shell, attached with the phone's grid, typed into, read back from its packed screens, and
//! resized; its wheel turned back through its output, which a paste or what's typed brings back
//! to the bottom; a tap on a program that tracks the mouse told to it as a click at its cell; a
//! second phone attached to it shows it at the first one's size, flagged as led elsewhere, on the
//! terminal's own ground from its first screen, until it types; watched, as a card shows it, it
//! streams at the size another device leads and takes no keys, until its page takes it, on the
//! one stream it was attached on, and gives the size back once let go; and closed on one phone,
//! it's let go on the other.

use std::cell::Cell;

use koyo_gateway_control::DeviceId;
use koyo_phone::packed::{LEADS_ELSEWHERE, MOUSE_TRACKING, Unpacked};
use koyo_phone::{Act, Answer, PhoneError, Request, Service, ServiceState, Update};
use koyo_term_control::{Handle, Size};

use super::{Host, TestPhone, repository, stands, started};

fn grid(cols: u16, rows: u16) -> Size {
    Size {
        cols,
        rows,
        cell_width_px: 8,
        cell_height_px: 16,
    }
}

impl TestPhone {
    fn act(&self, host: DeviceId, terminal: &Handle, act: Act) {
        let request = Request::Terminal {
            host,
            terminal: terminal.clone(),
            act,
        };
        assert_eq!(self.phone().request(request).unwrap(), Answer::Done);
    }

    /// Joins `host`'s pool, opens a terminal in a repository there and attaches it at 80 by 24:
    /// the host's device and the terminal.
    pub fn opened(&self, host: &Host) -> (DeviceId, Handle) {
        let project = host.root().join("project");
        repository(&project).unwrap();
        self.join(host);
        let device = host.device().unwrap();
        let opened = self.phone().request(Request::OpenTerminal {
            host: device,
            worktree: project,
        });
        let Ok(Answer::Terminal(record)) = opened else {
            panic!("opening a terminal was answered {opened:?}");
        };
        self.act(device, &record.handle, Act::Attach { grid: grid(80, 24) });
        (device, record.handle)
    }

    /// `terminal`'s screens until one where `holds` holds.
    fn screen(&self, terminal: &Handle, what: &str, holds: impl Fn(&Unpacked) -> bool) -> Unpacked {
        self.until(what, |update| match update {
            Update::Frame {
                terminal: shown, ..
            } if shown == terminal => {
                let screens = self.screens.lock().unwrap();
                screens.get(&terminal.0).filter(|screen| holds(screen)).cloned()
            }
            _ => None,
        })
    }
}

fn led_elsewhere(screen: &Unpacked) -> bool {
    screen.flags & LEADS_ELSEWHERE != 0
}

/// Whether `screen` shows a line that is `line` alone.
fn shows(screen: &Unpacked, line: &str) -> bool {
    screen.text().lines().any(|shown| shown.trim_end() == line)
}

#[test]
fn a_phone_types_into_a_hosts_terminal_reads_it_and_leads_its_size_once_it_types() {
    let alpha = started("alpha");
    let first = TestPhone::new();
    let (host, terminal) = first.opened(&alpha);
    let marker = "koyo-phone-marker";
    first.act(
        host,
        &terminal,
        Act::Type {
            text: format!("echo {marker}"),
        },
    );
    first.act(
        host,
        &terminal,
        Act::Key {
            key: "enter".to_owned(),
        },
    );
    let screen = first.screen(&terminal, "the marker echoed", |screen| {
        shows(screen, marker)
    });
    assert_eq!((screen.cols, screen.rows), (80, 24));
    assert!(!led_elsewhere(&screen));

    first.act(host, &terminal, Act::Resize { grid: grid(60, 20) });
    first.screen(&terminal, "the screen at the new grid", |screen| {
        (screen.cols, screen.rows) == (60, 20) && !led_elsewhere(screen)
    });

    let second = TestPhone::new();
    second.join(&alpha);
    second.act(
        host,
        &terminal,
        Act::Attach {
            grid: grid(100, 30),
        },
    );
    let seen = second.screen(&terminal, "the second phone taking the size on open", |screen| {
        (screen.cols, screen.rows) == (100, 30) && !led_elsewhere(screen)
    });
    assert_eq!(
        seen.background,
        koyo_themes::Theme::default_for(true).colors.background,
        "the first screen after attaching isn't on the terminal's ground"
    );
    first.screen(
        &terminal,
        "the first phone told it's led elsewhere",
        |screen| (screen.cols, screen.rows) == (100, 30) && led_elsewhere(screen),
    );
    first.act(host, &terminal, Act::Lead);
    first.screen(&terminal, "the first phone taking lead back", |screen| {
        (screen.cols, screen.rows) == (60, 20) && !led_elsewhere(screen)
    });
    second.screen(
        &terminal,
        "the second phone told it's led elsewhere",
        |screen| (screen.cols, screen.rows) == (60, 20) && led_elsewhere(screen),
    );
    second.act(
        host,
        &terminal,
        Act::Type {
            text: " ".to_owned(),
        },
    );
    second.screen(&terminal, "the second phone leading the size again", |screen| {
        (screen.cols, screen.rows) == (100, 30) && !led_elsewhere(screen)
    });
    first.screen(
        &terminal,
        "the first phone told it's led elsewhere again",
        |screen| (screen.cols, screen.rows) == (100, 30) && led_elsewhere(screen),
    );
}

/// How many views `host`'s terminal daemon attached `terminal` in, as it logs each.
fn attaches(host: &Host, terminal: &Handle) -> usize {
    let log = std::fs::read_to_string(host.terminals_log()).unwrap();
    let attached = format!("{terminal}: client ");
    (log.lines())
        .filter(|line| line.contains(&attached) && line.contains(" attached on lane "))
        .count()
}

#[test]
fn a_watched_terminal_streams_without_sizing_it_until_taken_in_control_and_given_back() {
    let alpha = started("alpha");
    let first = TestPhone::new();
    let (host, terminal) = first.opened(&alpha);
    let typed = |text: &str| Act::Type {
        text: text.to_owned(),
    };
    first.act(host, &terminal, typed("echo watched-$((40+2))\n"));
    let watcher = TestPhone::new();
    watcher.join(&alpha);
    watcher.act(host, &terminal, Act::Watch);
    let seen = watcher.screen(&terminal, "the watched terminal's first screen", |screen| {
        shows(screen, "watched-42")
    });
    assert_eq!((seen.cols, seen.rows, led_elsewhere(&seen)), (80, 24, true));
    let views = attaches(&alpha, &terminal);
    let refused = watcher.phone().request(Request::Terminal {
        host,
        terminal: terminal.clone(),
        act: typed("x"),
    });
    assert_eq!(refused, Err(PhoneError::NotAttached(terminal.clone())));
    first.act(host, &terminal, typed("echo streamed-$((40+2))\n"));
    watcher.screen(&terminal, "what's typed elsewhere, as it comes", |screen| {
        shows(screen, "streamed-42")
    });

    watcher.act(
        host,
        &terminal,
        Act::Attach {
            grid: grid(100, 30),
        },
    );
    watcher.act(host, &terminal, typed(" "));
    watcher.screen(&terminal, "the watcher in control, leading", |screen| {
        (screen.cols, screen.rows) == (100, 30) && !led_elsewhere(screen)
    });
    assert_eq!(attaches(&alpha, &terminal), views, "taken on the stream it was watched on");

    watcher.act(host, &terminal, Act::Detach);
    watcher.screen(&terminal, "control let go, still watched at its kept size", |screen| {
        (screen.cols, screen.rows) == (100, 30) && led_elsewhere(screen)
    });
    first.act(host, &terminal, Act::Lead);
    first.screen(&terminal, "first phone taking lead back restores its size", |screen| {
        (screen.cols, screen.rows) == (80, 24) && !led_elsewhere(screen)
    });
    watcher.screen(&terminal, "watcher sees first phone's size", |screen| {
        (screen.cols, screen.rows) == (80, 24) && led_elsewhere(screen)
    });
    first.act(host, &terminal, typed("echo still-$((40+2))\n"));
    watcher.screen(&terminal, "what's typed elsewhere once given back", |screen| {
        shows(screen, "still-42")
    });
    assert_eq!(attaches(&alpha, &terminal), views, "let go, still on that stream");

    watcher.act(host, &terminal, Act::Unwatch);
    let unwatched = watcher.phone().request(Request::Terminal {
        host,
        terminal: terminal.clone(),
        act: Act::Unwatch,
    });
    assert_eq!(unwatched, Err(PhoneError::NotAttached(terminal)));
}

#[test]
fn a_phone_turns_a_terminals_wheel_back_through_its_output_and_a_paste_or_typing_brings_it_down() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    let (host, terminal) = phone.opened(&alpha);
    let typed = |text: &str| Act::Type {
        text: text.to_owned(),
    };
    phone.act(host, &terminal, typed("seq -f 'line-%g' 100\n"));
    phone.screen(&terminal, "the last line printed", |screen| {
        shows(screen, "line-100")
    });
    let back = Act::Wheel {
        rows: -40,
        col: 0,
        row: 0,
    };
    phone.act(host, &terminal, back.clone());
    phone.screen(&terminal, "the lines forty rows back", |screen| {
        shows(screen, "line-50") && !shows(screen, "line-100")
    });
    phone.act(
        host,
        &terminal,
        Act::Paste {
            text: " ".to_owned(),
        },
    );
    phone.screen(&terminal, "the bottom again once pasted into", |screen| {
        shows(screen, "line-100")
    });
    phone.act(host, &terminal, back);
    phone.screen(&terminal, "the lines back again", |screen| {
        !shows(screen, "line-100")
    });
    phone.act(host, &terminal, typed(" "));
    phone.screen(&terminal, "the bottom again once typed into", |screen| {
        shows(screen, "line-100")
    });
}

#[test]
fn a_phones_tap_on_a_program_tracking_the_mouse_is_a_click_at_its_cell() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    let (host, terminal) = phone.opened(&alpha);
    phone.act(
        host,
        &terminal,
        Act::Type {
            text: "printf '\\033[?1000h\\033[?1006h'; cat -v\n".to_owned(),
        },
    );
    phone.screen(&terminal, "the program tracking the mouse", |screen| {
        screen.flags & MOUSE_TRACKING != 0
    });
    phone.act(host, &terminal, Act::Click { col: 5, row: 3 });
    phone.act(
        host,
        &terminal,
        Act::Key {
            key: "enter".to_owned(),
        },
    );
    phone.screen(&terminal, "the click read at the cell tapped", |screen| {
        shows(screen, "^[[<0;6;4M^[[<0;6;4m")
    });
}

#[test]
fn a_terminal_closed_on_one_phone_is_let_go_on_another_that_has_it_attached() {
    let alpha = started("alpha");
    let first = TestPhone::new();
    let (host, terminal) = first.opened(&alpha);
    let second = TestPhone::new();
    second.join(&alpha);
    second.act(host, &terminal, Act::Attach { grid: grid(80, 24) });
    second.screen(&terminal, "the second phone's first screen", |_| true);

    first.act(host, &terminal, Act::Close);
    second.until("the second phone told the terminal closed", |update| {
        matches!(update, Update::TerminalClosed { terminal: closed, .. } if *closed == terminal)
            .then_some(())
    });
    let typed = second.phone().request(Request::Terminal {
        host,
        terminal: terminal.clone(),
        act: Act::Type {
            text: "x".to_owned(),
        },
    });
    assert_eq!(typed, Err(PhoneError::NotAttached(terminal)));
}

#[test]
fn a_terminal_whose_connection_ends_says_so_and_takes_no_keys_until_attached_again() {
    let alpha = started("alpha");
    let phone = TestPhone::new();
    let (host, terminal) = phone.opened(&alpha);
    phone.act(
        host,
        &terminal,
        Act::Type {
            text: "echo before-the-cut\n".to_owned(),
        },
    );
    phone.screen(&terminal, "the first marker", |screen| {
        shows(screen, "before-the-cut")
    });
    let link = |up: bool, service: ServiceState| {
        let terminal = terminal.clone();
        let (linked, stood) = (Cell::new(false), Cell::new(false));
        move |update: &Update| {
            match update {
                Update::TerminalLink {
                    terminal: of,
                    attached,
                    ..
                } if *of == terminal && *attached == up => linked.set(true),
                Update::State(state)
                    if stands(state, host, Service::Terminals).as_ref() == Some(&service) =>
                {
                    stood.set(true);
                }
                _ => {}
            }
            (linked.get() && stood.get()).then_some(())
        }
    };

    let port = alpha.port().unwrap();
    alpha.stop_gateway().unwrap();
    phone.until(
        "the terminal's connection down, the terminals offline",
        link(false, ServiceState::Offline),
    );
    let typed = phone.phone().request(Request::Terminal {
        host,
        terminal: terminal.clone(),
        act: Act::Type {
            text: "echo lost-$((40+2))\n".to_owned(),
        },
    });
    assert_eq!(typed, Err(PhoneError::NotAttached(terminal.clone())));

    alpha.start_gateway(port).unwrap();
    phone.until(
        "the terminal attached again, the terminals online",
        link(true, ServiceState::Online),
    );
    phone.act(
        host,
        &terminal,
        Act::Type {
            text: "echo found-$((40+2))\n".to_owned(),
        },
    );
    let screen = phone.screen(&terminal, "what's typed once attached again", |screen| {
        shows(screen, "found-42")
    });
    assert!(!shows(&screen, "lost-42"));
    assert!(screen.text().contains("before-the-cut"));
}
