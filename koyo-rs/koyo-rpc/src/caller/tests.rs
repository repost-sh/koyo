use tonic::metadata::MetadataValue;

use super::*;

fn call(origin: Option<Origin>, header: Option<&'static str>) -> Request<()> {
    let mut request = Request::new(());
    if let Some(origin) = origin {
        request.extensions_mut().insert(origin);
    }
    if let Some(header) = header {
        request
            .metadata_mut()
            .insert(CALLER_HEADER, MetadataValue::from_static(header));
    }
    request
}

#[test]
fn a_call_on_the_own_socket_is_this_machines_whatever_it_names() {
    let named = call(Some(Origin::Here), Some("device 00ff"));
    assert_eq!(Caller::of(&named).unwrap(), Caller::Here);
}

#[test]
fn a_forwarded_call_is_the_caller_it_names() {
    let device = call(Some(Origin::Forwarded), Some("device 00ffab"));
    assert_eq!(Caller::of(&device).unwrap(), Caller::Device("00ffab".into()));
    let container = call(Some(Origin::Forwarded), Some("container cl-node-a1"));
    assert_eq!(
        Caller::of(&container).unwrap(),
        Caller::Container("cl-node-a1".into())
    );
}

#[test]
fn a_forwarded_call_that_names_no_caller_is_refused_not_taken_for_this_machines() {
    for header in [None, Some("device"), Some("device xyz"), Some("someone else"), Some("container a/b")] {
        let refused = Caller::of(&call(Some(Origin::Forwarded), header)).unwrap_err();
        assert_eq!(refused.code(), tonic::Code::Unauthenticated, "{header:?}");
    }
}

#[test]
fn a_call_by_a_door_is_its_containers() {
    let door = call(Some(Origin::Door("cl-node-a1".into())), Some("device 00ff"));
    assert_eq!(Caller::of(&door).unwrap(), Caller::Container("cl-node-a1".into()));
}

#[test]
fn a_call_on_no_listener_is_no_ones() {
    assert_eq!(
        Caller::of(&call(None, None)).unwrap_err().code(),
        tonic::Code::Internal
    );
}

#[test]
fn a_caller_names_itself_as_the_gateway_writes_it() {
    for caller in [Caller::Device("00ff".into()), Caller::Container("cl-a".into())] {
        let header: &'static str = Box::leak(caller.header().unwrap().into_boxed_str());
        assert_eq!(Caller::of(&call(Some(Origin::Forwarded), Some(header))).unwrap(), caller);
    }
    assert_eq!(Caller::Here.header(), None);
}
