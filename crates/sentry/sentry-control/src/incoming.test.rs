use super::*;
use crate::event::{ExitStatus, MemoryCause};
use crate::frame::split;

fn decode(frame: &[u8]) -> Result<Incoming, Error> {
    match split(frame)? {
        Some((f, _)) => Incoming::decode(f),
        None => panic!("a whole frame did not split"),
    }
}

#[test]
fn every_event_round_trips() {
    let events = [
        Event::Started { pid: 2 },
        Event::Exited {
            pid: 2,
            status: ExitStatus::Exited(3),
            core: false,
        },
        Event::Exited {
            pid: 9,
            status: ExitStatus::Signaled(11),
            core: true,
        },
        Event::EndedForMemory {
            pid: 4,
            cause: MemoryCause::Wall,
            comm: "cc1".into(),
            resident_pages: 4096,
        },
        Event::EndedForMemory {
            pid: 5,
            cause: MemoryCause::Churn,
            comm: String::new(),
            resident_pages: 0,
        },
    ];
    for event in events {
        let frame = event.encode();
        assert_eq!(&frame[4..8], &[0, 0, 0, 0], "an event carries ID 0");
        assert_eq!(decode(&frame).ok(), Some(Incoming::Event(event)));
    }
}

#[test]
fn the_worked_exit() {
    let frame = Event::Exited {
        pid: 2,
        status: ExitStatus::Exited(0),
        core: false,
    }
    .encode();
    assert_eq!(
        frame,
        [
            0x0f, 0, 0, 0, 0, 0, 0, 0, 0xca, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0
        ]
    );
}

#[test]
fn replies_keep_their_ids() {
    let frame = Reply::Spawned { pid: 2 }.encode(17);
    assert_eq!(
        decode(&frame).ok(),
        Some(Incoming::Reply {
            id: 17,
            reply: Reply::Spawned { pid: 2 }
        })
    );
}

#[test]
fn other_kinds_are_refused() {
    for kind in [0u8, 1, 15, 100, 109, 200, 204, 255] {
        let frame = crate::frame::encode_frame(1, kind, |_| {});
        assert!(
            matches!(decode(&frame), Err(Error::UnknownKind { .. })),
            "kind {kind}"
        );
    }
    let mut cause = Vec::new();
    cause.extend_from_slice(&4i32.to_le_bytes());
    cause.push(2);
    assert!(matches!(
        Event::decode(Event::ENDED_FOR_MEMORY, &cause),
        Err(Error::UnknownCause { cause: 2, .. })
    ));
}

#[test]
fn exit_codes() {
    assert_eq!(ExitStatus::Exited(3).code(), 3);
    assert_eq!(ExitStatus::Signaled(9).code(), 137);
}
