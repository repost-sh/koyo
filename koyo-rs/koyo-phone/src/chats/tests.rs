use koyo_chat_api::events::{Appended, Event};
use koyo_chat_api::ids::{ItemId, RunId, ThreadId, Time};
use koyo_chat_api::methods::ThreadSnapshot;
use koyo_chat_api::model::{Beside, Item, ItemBody, ItemStatus, Text, Thread, TitleSource};
use koyo_chat_api::replica::Replica;
use koyo_pool_api::DeviceId;

use super::held::{Held, OpenOutcome, Slot};
use crate::feed::Feed;

fn snapshot(id: &str, item: &str, seq: u64) -> ThreadSnapshot {
    let tid = ThreadId(id.into());
    ThreadSnapshot {
        thread: Thread {
            id: tid.clone(),
            cwd: "/src/app".into(),
            title: "Fresh title".into(),
            title_source: TitleSource::Seed,
            provider: "claude".into(),
            model: None,
            effort: None,
            fast: false,
            permission: None,
            plan: false,
            context_window: None,
            session_id: None,
            resume_at: None,
            files_settled_at: None,
            queue_held: false,
            tab_open: true,
            parent: None,
            progress: None,
            folders: Vec::new(),
            arrival: None,
            brief: None,
            swarm: None,
            artifacts: Vec::new(),
            additional_directories: Vec::new(),
            agent: None,
            orchestrator: None,
            created_at: Time("2026-01-01T00:00:00Z".into()),
            updated_at: Time("2026-01-01T00:00:00Z".into()),
            read_at: None,
            seq,
        },
        beside: Beside::default(),
        runs: Vec::new(),
        items: vec![Item {
            id: ItemId(item.into()),
            thread_id: tid,
            run_id: RunId("r1".into()),
            ordinal: 1,
            status: ItemStatus::Running,
            body: ItemBody::AssistantText(Text {
                text: "Hello ".into(),
                images: Vec::new(),
            }),
            seq,
            at: None,
        }],
        requests: Vec::new(),
    }
}

#[test]
fn finish_open_replays_buffered_appends_and_signals_close_when_left_in_flight() {
    let host = DeviceId::from_bytes([1; 32]);
    let tid = ThreadId("t1".into());
    let key = (host, tid.clone());
    let feed = Feed::default();
    let mut held = Held::default();

    let (gen1, since1) = held.begin_open(key.clone(), &feed);
    assert_eq!(since1, None);
    if let Some(Slot::Opening { pending, .. }) = held.threads.get_mut(&key) {
        pending.push(Event::ItemAppended(Appended {
            thread_id: tid,
            item_id: ItemId("i1".into()),
            text: "world".into(),
        }));
    }
    let should_close = held.finish_open(
        &key,
        gen1,
        OpenOutcome::Full(Box::new(Replica::new(snapshot("t1", "i1", 5)))),
        &feed,
    );
    assert!(!should_close);
    let Some(Slot::Open(replica)) = held.threads.get(&key) else {
        panic!("thread slot did not transition to Open");
    };
    assert_eq!(replica.items[0].body.text(), Some("Hello world"));

    let (gen2, _) = held.begin_open(key.clone(), &feed);
    held.threads.remove(&key);
    let should_close = held.finish_open(
        &key,
        gen2,
        OpenOutcome::Full(Box::new(Replica::new(snapshot("t1", "i1", 5)))),
        &feed,
    );
    assert!(should_close);
}

#[test]
fn warm_and_leave_populate_cache_for_incremental_reopen() {
    let host = DeviceId::from_bytes([2; 32]);
    let tid = ThreadId("t2".into());
    let key = (host, tid);
    let feed = Feed::default();
    let mut held = Held::default();

    held.finish_warm(
        key.clone(),
        OpenOutcome::Full(Box::new(Replica::new(snapshot("t2", "i1", 5)))),
        None,
        &feed,
    );
    assert!(held.cached.contains_key(&key));

    let (gen1, since_seq) = held.begin_open(key.clone(), &feed);
    assert_eq!(since_seq, Some(5));
    let mut delta = snapshot("t2", "i2", 6);
    delta.items[0].ordinal = 2;
    let should_close = held.finish_open(&key, gen1, OpenOutcome::Delta(Box::new(delta)), &feed);
    assert!(!should_close);
    let Some(Slot::Open(replica)) = held.threads.get(&key) else {
        panic!("thread slot did not transition to Open");
    };
    assert_eq!(replica.seq(), 6);
    assert_eq!(replica.items.len(), 2);

    held.leave(&key);
    assert!(!held.threads.contains_key(&key));
    assert_eq!(held.cached.get(&key).map(|entry| entry.replica.seq()), Some(6));
}

#[test]
fn a_thread_cut_off_as_it_opened_waits_to_be_opened_from_what_was_kept_unless_its_left() {
    let host = DeviceId::from_bytes([3; 32]);
    let key = (host, ThreadId("t3".into()));
    let feed = Feed::default();
    let mut held = Held::default();
    let full = OpenOutcome::Full(Box::new(Replica::new(snapshot("t3", "i1", 5))));
    held.finish_warm(key.clone(), full, None, &feed);

    let (generation, _) = held.begin_open(key.clone(), &feed);
    held.abort_open(key.clone(), generation, true);
    let waiting = held.begin_waiting(host, &feed);
    let [begun] = &waiting[..] else {
        panic!("{} threads waited", waiting.len());
    };
    assert_eq!((&begun.key, begun.since_seq), (&key, Some(5)));

    held.abort_open(key.clone(), begun.generation, true);
    held.leave(&key);
    assert!(
        held.begin_waiting(host, &feed).is_empty(),
        "one left waits no more"
    );
}
