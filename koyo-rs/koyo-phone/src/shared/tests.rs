use std::collections::HashMap;

use koyo_workspace_api::WorktreeId;

use crate::answered::Answered;
use crate::fixtures::shared;
use crate::follows::{self, Followed};
use crate::home::Part;
use crate::layouts;

#[test]
fn a_mac_let_go_takes_what_was_followed_of_it_and_what_its_app_listed_along() {
    let (phone, mac, _going) = shared("let-go");
    follows::follow(&phone, &Followed::Part(mac, Part::Tabs)).unwrap();
    let listed = HashMap::from([(WorktreeId("km".to_owned()), Vec::new())]);
    layouts::took(&phone, mac, listed, (Some(1), 1));
    assert!(phone.follows.follows(&Followed::Part(mac, Part::Tabs)));
    phone.let_go(&mac);
    assert!(!phone.follows.follows(&Followed::Part(mac, Part::Tabs)), "its tabs still followed");
    let mut taken = Answered::default();
    assert!(layouts::take(&phone, mac, &mut taken).is_empty(), "what its app listed is still held");
}
