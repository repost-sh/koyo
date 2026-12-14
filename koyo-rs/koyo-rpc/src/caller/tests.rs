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
fn a_call_by_a_door_is_its_containers() {
    let door = Origin::Door("cl-node-a1".into());
    assert_eq!(
        Caller::of(&door, &naming(Some("device 00ff"))).unwrap(),
        Caller::Container("cl-node-a1".into())
    );
}

#[test]
fn a_caller_names_itself_as_the_gateway_writes_it() {
    for caller in [Caller::Device("00ff".into()), Caller::Container("cl-a".into())] {
        let header: &'static str = Box::leak(caller.header().unwrap().into_boxed_str());
        assert_eq!(Caller::of(&Origin::Forwarded, &naming(Some(header))).unwrap(), caller);
    }
    assert_eq!(Caller::Here.header(), None);
}
