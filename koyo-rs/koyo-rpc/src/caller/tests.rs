use tonic::metadata::MetadataValue;

use super::*;

fn naming(header: Option<&'static str>) -> MetadataMap {
    let mut metadata = MetadataMap::new();
    if let Some(header) = header {
        metadata.insert(CALLER_HEADER, MetadataValue::from_static(header));
    }
    metadata
}

#[test]
fn a_call_on_the_own_socket_is_this_machines_whatever_it_names() {
    let named = naming(Some("device 00ff"));
    assert_eq!(Caller::of(&Origin::Here, &named).unwrap(), Caller::Here);
}

#[test]
fn a_forwarded_call_is_the_caller_it_names() {
    let device = naming(Some("device 00ffab"));
    assert_eq!(
        Caller::of(&Origin::Forwarded, &device).unwrap(),
        Caller::Device("00ffab".into())
    );
    let container = naming(Some("container cl-node-a1"));
    assert_eq!(
        Caller::of(&Origin::Forwarded, &container).unwrap(),
        Caller::Container("cl-node-a1".into())
    );
}

#[test]
fn a_forwarded_call_that_names_no_caller_is_refused_not_taken_for_this_machines() {
    for header in [None, Some("device"), Some("device xyz"), Some("someone else"), Some("container a/b")] {
        let refused = Caller::of(&Origin::Forwarded, &naming(header)).unwrap_err();
        assert_eq!(refused.code(), tonic::Code::Unauthenticated, "{header:?}");
    }
}

#[test]
fn a_door_call_names_its_chat_as_it_writes_it_and_nothing_else_reads() {
    let id = "019b2a3c-0000-7000-8000-000000000001";
    for chat in [DoorChat::Chat(id.into()), DoorChat::Cli(id.into())] {
        let mut metadata = MetadataMap::new();
        metadata.insert(CHAT_HEADER, chat.header().parse().unwrap());
        assert_eq!(DoorChat::named(&metadata), Some(chat));
    }
    for named in ["chat", "chat ", "thread 1", "cli a/b", "chat a b"] {
        assert!(named.parse::<DoorChat>().is_err(), "{named}");
    }
    assert_eq!(DoorChat::named(&MetadataMap::new()), None);
}

#[test]
fn a_caller_names_itself_as_the_gateway_writes_it() {
    for caller in [Caller::Device("00ff".into()), Caller::Container("cl-a".into())] {
        let header: &'static str = Box::leak(caller.header().unwrap().into_boxed_str());
        assert_eq!(Caller::of(&Origin::Forwarded, &naming(Some(header))).unwrap(), caller);
    }
    assert_eq!(Caller::Here.header(), None);
}
