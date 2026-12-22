//! Two hosts, the Mac `alpha` and the server `beta`: while the phone calls `beta` again after its
//! connection ended, its address taking the connection and never answering, `alpha`'s changes come
//! as they're made.

use std::cell::RefCell;
use std::net::TcpListener;

use koyo_host::daemons::Machine;
use koyo_phone::{Answer, DeviceState, Request, Update};

use super::super::{TestPhone, WAIT, homes, standing, started, started_as};

#[test]
fn one_host_called_again_holds_back_no_other_hosts_changes() {
    let alpha = started("alpha");
    let beta = started_as("beta", Machine::Server);
    let code = alpha.code(WAIT).unwrap();
    beta.gateway().unwrap().join_pool(code, false).unwrap();
    let (on_alpha, on_beta) = (alpha.device().unwrap(), beta.device().unwrap());
    let phone = TestPhone::new();
    phone.join(&alpha);
    phone.until_state("both hosts connected", |state| {
        [on_alpha, on_beta].iter().all(|host| standing(state, *host) == Some(DeviceState::Connected))
    });
    for host in [on_alpha, on_beta] {
        assert_eq!(phone.phone().request(Request::Home { host }), Ok(Answer::Done));
    }
    phone.until("the first home", |update| homes::of(update).map(drop));

    let port = beta.port().unwrap();
    beta.stop_gateway().unwrap();
    let _silent = TcpListener::bind(("127.0.0.1", port)).unwrap();
    phone.until_state("beta called again", |state| {
        standing(state, on_beta) == Some(DeviceState::Reconnecting)
    });
    let site = alpha.project("site").unwrap();
    let beta_then = RefCell::new(Some(DeviceState::Reconnecting));
    phone.until("alpha's project in the home", |update| {
        if let Update::State(state) = update {
            *beta_then.borrow_mut() = standing(state, on_beta);
        }
        homes::at(homes::of(update)?, &site).map(drop)
    });
    assert_eq!(
        beta_then.into_inner(),
        Some(DeviceState::Reconnecting),
        "alpha's change came only once beta was found out of reach"
    );
}
