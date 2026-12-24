//! A phone told to reach its hosts again, as its app is back in front, with a terminal attached: a
//! host whose gateway is back is connected and the terminal attached again at once, whatever the
//! phone waits between its own tries.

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
