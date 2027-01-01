#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::fd::AsFd as _;
use std::sync::mpsc;
use std::thread;

use agentrun_guest_wire::operations::SentryEndKind;
use agentrun_sentry_control::{ControlClient, ExitStatus, FRAME_BOUND, encode_frame};

use super::*;

use crate::sentry::fake;

use fake::{FakeSentry, connected};

/// A link over a fake sentry that runs `serve` after its hello, the reader on a thread, and the
/// ends for memory it heard.
fn linked(
    serve: impl FnOnce(&mut FakeSentry) + Send + 'static,
) -> (
    Arc<Link>,
    thread::JoinHandle<String>,
    mpsc::Receiver<MemoryEnd>,
    thread::JoinHandle<FakeSentry>,
) {
    let (agent, mut sentry) = connected();
    let fake = thread::spawn(move || {
        sentry.hello();
        serve(&mut sentry);
        sentry
    });
    let (sender, reader) = ControlClient::hello(agent).unwrap().split().unwrap();
    let (ends, heard) = mpsc::channel();
    let ends = parking_lot::Mutex::new(ends);
    let link = Link::new(
        sender,
        Box::new(move |end: &MemoryEnd| {
            let _ = ends.lock().send(end.clone());
        }),
    );
    let reading = Arc::clone(&link);
    let reader = thread::spawn(move || reading.read(reader));
    (link, reader, heard, fake)
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn replies_meet_their_requests_by_id_and_a_posted_request_waits_for_nothing() {
    let (link, reader, _, fake) = linked(|sentry| {
        let (signal, request) = sentry.request().unwrap();
        assert_eq!(
            request,
            Request::Signal {
                pid: 4,
                signal: 15,
                group: true
            }
        );
        let (list, request) = sentry.request().unwrap();
        assert_eq!(request, Request::List);
        // The posted request's reply comes first and is dropped.
        sentry.reply(signal, &Reply::Done);
        sentry.reply(list, &Reply::List(Vec::new()));
    });
    link.post(&Request::Signal {
        pid: 4,
        signal: 15,
        group: true,
    })
    .unwrap();
    assert_eq!(
        link.call_blocking(&Request::List, Duration::from_secs(10)),
        Ok(Reply::List(Vec::new()))
    );
    let sentry = fake.join().unwrap();
    drop(sentry);
    assert_eq!(
        reader.join().unwrap(),
        "the sentry closed the control connection"
    );
    assert!(!link.alive());
    assert!(link.post(&Request::List).is_err());
}

#[test]
fn an_exit_before_or_after_its_leaders_reply_ends_the_leader() {
    let (link, reader, _, fake) = linked(|sentry| {
        // An orphan's exit before any start: another process's, never a leader's.
        sentry.event(&Event::Exited {
            pid: 2,
            status: ExitStatus::Exited(9),
            core: false,
        });
        let (first, _) = sentry.request().unwrap();
        assert_eq!(sentry.fds.len(), 1);
        // The exit comes before the reply to its start.
        sentry.event(&Event::Exited {
            pid: 3,
            status: ExitStatus::Signaled(9),
            core: false,
        });
        sentry.reply(first, &Reply::Spawned { pid: 3 });
        let (second, _) = sentry.request().unwrap();
        sentry.reply(second, &Reply::Spawned { pid: 2 });
        sentry.event(&Event::Started { pid: 2 });
        sentry.event(&Event::Exited {
            pid: 2,
            status: ExitStatus::Exited(4),
            core: false,
        });
        sentry.request();
    });
    let runtime = runtime();
    let (input, _keep) = std::io::pipe().unwrap();
    let (early, reply) = link
        .spawn(
            Spawn {
                argv: vec![b"/bin/true".to_vec()],
                ..Spawn::default()
            },
            &[input.as_fd()],
        )
        .unwrap();
    assert_eq!(
        runtime.block_on(reply).unwrap(),
        Ok(Reply::Spawned { pid: 3 })
    );
    assert_eq!(early.pid(), 3);
    assert_eq!(runtime.block_on(early.ended()), 137);
    let (later, reply) = link.spawn(Spawn::default(), &[]).unwrap();
    assert_eq!(
        runtime.block_on(reply).unwrap(),
        Ok(Reply::Spawned { pid: 2 })
    );
    // The orphan's exit of pid 2 from before the start does not end the new leader.
    assert_eq!(runtime.block_on(later.ended()), 4);
    link.shutdown();
    reader.join().unwrap();
    fake.join().unwrap();
}

#[test]
fn an_end_for_memory_marks_its_leader_and_is_heard() {
    let (link, reader, heard, fake) = linked(|sentry| {
        let (id, _) = sentry.request().unwrap();
        sentry.reply(id, &Reply::Spawned { pid: 5 });
        sentry.event(&Event::EndedForMemory {
            pid: 5,
            cause: MemoryCause::Wall,
            comm: "hog".to_string(),
            resident_pages: 100,
        });
        sentry.event(&Event::Exited {
            pid: 5,
            status: ExitStatus::Signaled(9),
            core: false,
        });
        sentry.request();
    });
    let runtime = runtime();
    let (leader, reply) = link.spawn(Spawn::default(), &[]).unwrap();
    runtime.block_on(reply).unwrap().unwrap();
    assert_eq!(runtime.block_on(leader.ended()), 137);
    assert!(leader.oom_killed());
    let end = heard.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(
        (end.pid, end.comm.as_str(), end.resident_pages),
        (5, "hog", 100)
    );
    link.shutdown();
    reader.join().unwrap();
    fake.join().unwrap();
}

#[test]
fn frames_of_no_reply_are_dropped_and_a_reply_that_does_not_decode_fails_its_request() {
    let (link, reader, _, fake) = linked(|sentry| {
        let (id, _) = sentry.request().unwrap();
        sentry.send(&[4, 0, 0, 0, 1, 0, 0, 0]);
        sentry.send(&encode_frame(id, 99, |_| {}));
        sentry.send(&encode_frame(id, Reply::HEALTH, |_| {}));
        let (id, _) = sentry.request().unwrap();
        sentry.reply(id, &Reply::Done);
        sentry.request();
    });
    assert_eq!(
        link.call_blocking(&Request::Health, Duration::from_secs(10)),
        Err("the sentry's reply did not decode".to_string())
    );
    assert_eq!(
        link.call_blocking(&Request::List, Duration::from_secs(10)),
        Ok(Reply::Done)
    );
    link.shutdown();
    reader.join().unwrap();
    fake.join().unwrap();
}

#[test]
fn a_diagnostics_wait_is_bounded_and_its_late_reply_is_dropped() {
    let (link, reader, _, fake) = linked(|sentry| {
        let (late, _) = sentry.request().unwrap();
        let (next, _) = sentry.request().unwrap();
        sentry.reply(late, &Reply::Done);
        sentry.reply(next, &Reply::List(Vec::new()));
        sentry.request();
    });
    assert!(
        link.call_blocking(&Request::Health, Duration::from_millis(1))
            .unwrap_err()
            .contains("did not answer")
    );
    assert_eq!(
        link.call_blocking(&Request::List, Duration::from_secs(10)),
        Ok(Reply::List(Vec::new()))
    );
    link.shutdown();
    reader.join().unwrap();
    fake.join().unwrap();
}

#[test]
fn the_end_fails_every_pending_request_and_finishes_the_leaders() {
    let (link, reader, _, fake) = linked(|sentry| {
        let (id, _) = sentry.request().unwrap();
        sentry.reply(id, &Reply::Spawned { pid: 7 });
        let _ = sentry.request().unwrap();
        // A length field below 4 ends the sentry.
        sentry.send(&[3, 0, 0, 0]);
        sentry.request();
    });
    let runtime = runtime();
    let (leader, reply) = link.spawn(Spawn::default(), &[]).unwrap();
    runtime.block_on(reply).unwrap().unwrap();
    let pending = link.call(&Request::Threads, &[]).unwrap();
    assert_eq!(
        runtime.block_on(pending).unwrap(),
        Err(SENTRY_ENDED.to_string())
    );
    assert!(reader.join().unwrap().contains("truncated"));
    assert!(!link.alive());
    assert_eq!(leader.code(), None);
    assert_eq!(leader.sentry_end(), None);
    let end = SentryEnd {
        kind: SentryEndKind::Fault,
        panicked_at: None,
    };
    link.finish_all(137, &end);
    assert_eq!(leader.code(), Some(137));
    assert_eq!(leader.sentry_end(), Some(&end));
    // A leader ends once.
    leader.finish(0);
    assert_eq!(leader.code(), Some(137));
    link.shutdown();
    fake.join().unwrap();
}

#[test]
fn an_oversized_frame_ends_the_sentry() {
    let (link, reader, _, fake) = linked(|sentry| {
        sentry.send(&(FRAME_BOUND + 1).to_le_bytes());
        sentry.request();
    });
    assert!(reader.join().unwrap().contains("above the bound"));
    assert!(link.spawn(Spawn::default(), &[]).is_err());
    link.shutdown();
    fake.join().unwrap();
}

#[test]
fn an_end_the_agent_makes_is_seen_at_once_and_the_readers_end_after_it_changes_nothing() {
    let (link, reader, _, fake) = linked(|sentry| {
        let (_, request) = sentry.request().unwrap();
        assert_eq!(request, Request::Threads);
    });
    let mut pending = link.call(&Request::Threads, &[]).unwrap();
    // The fake read the request and answers nothing; it is joined before the end, so no read of
    // it is asleep when the connection shuts.
    let sentry = fake.join().unwrap();
    link.end();
    assert!(!link.alive());
    assert_eq!(pending.try_recv(), Ok(Err(SENTRY_ENDED.to_string())));
    // Nothing is sent once the link is dead.
    assert_eq!(link.post(&Request::List), Err(SENTRY_ENDED.to_string()));
    assert_eq!(
        link.call(&Request::List, &[]).err(),
        Some(SENTRY_ENDED.to_string())
    );
    link.shutdown();
    drop(sentry);
    reader.join().unwrap();
    // The reader's own end, after the agent's, changed nothing.
    assert!(!link.alive());
}
