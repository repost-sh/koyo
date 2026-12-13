use futures::StreamExt as _;
use koyo_term_control::ErrorCode;

use super::*;

/// What `stream` sends now, until it would wait or it ends.
fn sent(stream: &mut LaneStream) -> Vec<pb::attach_response::Kind> {
    let mut sent = Vec::new();
    while let Some(Some(Ok(message))) = stream.next().now_or_never() {
        sent.extend(message.kind);
    }
    sent
}

fn output(kind: &pb::attach_response::Kind) -> Option<(u64, &[u8])> {
    match kind {
        pb::attach_response::Kind::Output(output) => Some((output.offset, &output.data)),
        _ => None,
    }
}

use futures::FutureExt as _;

#[test]
fn sends_in_order_and_drops_output_queued_before_a_bump() {
    let (lane, mut stream) = lane(1);
    assert!(lane.output(0, &Bytes::from_static(b"a")));
    lane.bump();
    assert!(lane.output(1, &Bytes::from_static(b"b")));
    lane.lagging();
    let sent = sent(&mut stream);
    assert_eq!(output(&sent[0]), Some((1, &b"b"[..])));
    assert!(matches!(sent[1], pb::attach_response::Kind::Lagging(_)));
    assert_eq!(sent.len(), 2);
}

#[test]
fn output_past_the_high_water_mark_is_refused_and_long_output_goes_in_pieces() {
    let (lane, mut stream) = lane(1);
    let long = Bytes::from(vec![b'x'; PIECE + 10]);
    assert!(lane.output(5, &long));
    assert!(!lane.output(0, &Bytes::from(vec![b'y'; HIGH_WATER])));
    assert!(!lane.drained());
    let sent = sent(&mut stream);
    assert_eq!(output(&sent[0]).map(|(at, data)| (at, data.len())), Some((5, PIECE)));
    assert_eq!(
        output(&sent[1]).map(|(at, data)| (at, data.len())),
        Some((5 + PIECE as u64, 10))
    );
    assert!(lane.drained());
}

#[test]
fn a_refusal_is_never_dropped_and_an_ended_lane_ends_its_stream() {
    let (lane, mut stream) = lane(1);
    lane.bump();
    lane.refused(&ProtocolError::new(ErrorCode::ControlRequired, "observers don't type"));
    lane.end();
    assert!(lane.output(0, &Bytes::from_static(b"late")));
    let sent = sent(&mut stream);
    assert!(
        matches!(&sent[0], pb::attach_response::Kind::Refused(refused) if refused.message == "observers don't type")
    );
    assert_eq!(sent.len(), 1);
    assert!(matches!(stream.next().now_or_never(), Some(None)));
}

#[test]
fn a_failed_lane_sends_what_it_held_then_its_error_and_ends() {
    let (lane, mut stream) = lane(1);
    lane.lagging();
    lane.fail(Status::invalid_argument("a second start"));
    lane.lagging();
    assert!(matches!(
        stream.next().now_or_never(),
        Some(Some(Ok(pb::AttachResponse { kind: Some(pb::attach_response::Kind::Lagging(_)) })))
    ));
    match stream.next().now_or_never() {
        Some(Some(Err(status))) => assert_eq!(status.code(), tonic::Code::InvalidArgument),
        other => panic!("{other:?}"),
    }
    assert!(matches!(stream.next().now_or_never(), Some(None)));
}

#[test]
fn a_dropped_stream_closes_the_lane_and_does_what_it_was_given() {
    let (lane, mut stream) = lane(1);
    let (told, heard) = std::sync::mpsc::channel();
    stream.on_drop(move || told.send(()).unwrap());
    drop(stream);
    assert!(lane.is_closed());
    heard.try_recv().unwrap();
}
