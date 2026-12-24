//! A phone told to reach its hosts again, as its app is back in front, with a terminal attached: a
//! host whose gateway is back is connected and the terminal attached again at once, whatever the
//! phone waits between its own tries. A chat opened while its host was out of reach opens then too.

use koyo_phone::{Answer, Request, Update};

use super::scratch::scratch;
use super::{TestPhone, WAIT, started};

#[test]
fn a_terminal_is_attached_again_as_soon_as_its_host_is_reached_again() {
    let alpha = started("alpha");
    let seed = koyo_gateway_control::random().unwrap();
    let phone = TestPhone::beating(WAIT * 10, seed, scratch("phone"));
    phone.opened(&alpha);
    let link = |up| {
        move |update: &Update| match update {
            Update::TerminalLink { attached, .. } if *attached == up => Some(()),
            _ => None,
        }
    };
    let port = alpha.port().unwrap();
    alpha.stop_gateway().unwrap();
    phone.until("the terminal's stream down", link(false));
    alpha.start_gateway(port).unwrap();
    let asked = phone.phone().request(Request::Reconnect {});
    assert_eq!(asked, Ok(Answer::Done));
    phone.until("the terminal attached again", link(true));
}

/// Its page stays up meanwhile, and nothing else asks for the chat again.
#[test]
fn a_chat_opened_while_its_host_is_out_of_reach_opens_once_it_is_reached() {
    let alpha = started("alpha");
    let seed = koyo_gateway_control::random().unwrap();
    let phone = TestPhone::beating(WAIT * 10, seed, scratch("phone"));
    phone.join(&alpha);
    let host = alpha.device().unwrap();
    let created = phone.phone().request(Request::CreateThread {
        host,
        cwd: alpha.root().display().to_string(),
    });
    let Ok(Answer::Thread(made)) = created else {
        panic!("a new chat was answered {created:?}");
    };
    let port = alpha.port().unwrap();
    alpha.stop_gateway().unwrap();
    let open = Request::OpenThread {
        host,
        thread: made.id.clone(),
    };
    assert_eq!(phone.phone().request(open), Ok(Answer::Done));
    alpha.start_gateway(port).unwrap();
    let asked = phone.phone().request(Request::Reconnect {});
    assert_eq!(asked, Ok(Answer::Done));
    phone.until("the chat open", |update| match update {
        Update::Thread { thread, .. } if thread.thread.id == made.id => Some(()),
        _ => None,
    });
}
