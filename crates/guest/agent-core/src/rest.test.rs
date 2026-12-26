use std::io;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::time::sleep;

use super::{DaemonGroup, ENVD_NAME, Rest};

const PORT: u16 = 49_983;
const AFTER: Duration = Duration::from_secs(5);
const DAEMON: u32 = 40;

/// What the fake group was asked, and what it answers.
#[derive(Debug, Default)]
struct Held {
    asked: Vec<&'static str>,
    busy: bool,
    /// Something starts in the group at the moment of the stop.
    races: bool,
    refuses: bool,
}

#[derive(Clone, Debug, Default)]
struct Group(Arc<Mutex<Held>>);

impl DaemonGroup for Group {
    fn stop(&self) -> io::Result<()> {
        let mut held = self.0.lock();
        held.asked.push("stop");
        if held.refuses {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        if std::mem::take(&mut held.races) {
            held.busy = true;
        }
        Ok(())
    }

    fn go_on(&self) -> io::Result<()> {
        self.0.lock().asked.push("go on");
        Ok(())
    }

    fn is_quiet(&self, pid: u32) -> bool {
        pid == DAEMON && !self.0.lock().busy
    }
}

/// A daemon that runs, and the task that lets it rest.
fn running() -> (Group, Arc<Rest>) {
    let group = Group::default();
    let rest = Arc::new(Rest::with(Some(Box::new(group.clone())), PORT, AFTER));
    tokio::spawn(Arc::clone(&rest).keep());
    rest.starting(Some(ENVD_NAME));
    rest.started(ENVD_NAME, DAEMON);
    (group, rest)
}

async fn seconds(seconds: u64) {
    // A little more than the time itself: a timer at the same moment may run after this one.
    sleep(Duration::from_secs(seconds) + Duration::from_millis(10)).await;
}

#[tokio::test(start_paused = true)]
async fn a_daemon_nobody_talks_to_rests_until_the_next_forward() {
    let (group, rest) = running();
    seconds(4).await;
    assert!(!rest.is_resting());
    seconds(1).await;
    assert!(rest.is_resting());
    // Nothing more is asked while it rests.
    seconds(600).await;
    assert_eq!(group.0.lock().asked, ["stop"]);
    // It is awake before the forward dials, and to the forward's end.
    let talk = rest.talk(PORT).unwrap();
    assert!(!rest.is_resting());
    assert_eq!(group.0.lock().asked, ["stop", "go on"]);
    seconds(60).await;
    assert!(!rest.is_resting());
    let other = rest.talk(PORT).unwrap();
    drop(talk);
    seconds(60).await;
    assert!(!rest.is_resting(), "the other forward is open");
    drop(other);
    seconds(4).await;
    assert!(!rest.is_resting());
    seconds(1).await;
    assert!(rest.is_resting());
}

#[tokio::test(start_paused = true)]
async fn each_forward_begins_the_time_anew_and_another_port_does_not() {
    let (_group, rest) = running();
    for _ in 0..5 {
        seconds(3).await;
        assert!(!rest.is_resting());
        drop(rest.talk(PORT));
    }
    assert!(rest.talk(8080).is_none());
    seconds(3).await;
    assert!(rest.talk(8080).is_none());
    seconds(2).await;
    assert!(rest.is_resting());
    assert!(rest.talk(8080).is_none());
    assert!(rest.is_resting(), "a forward elsewhere wakes nothing");
}

#[tokio::test(start_paused = true)]
async fn what_runs_in_its_group_keeps_it_awake() {
    let (group, rest) = running();
    group.0.lock().busy = true;
    seconds(60).await;
    assert!(!rest.is_resting());
    assert!(group.0.lock().asked.is_empty());
    group.0.lock().busy = false;
    seconds(5).await;
    assert!(rest.is_resting());
    // A command that came to be as it was stopped lets it go on at once.
    drop(rest.talk(PORT));
    group.0.lock().races = true;
    seconds(5).await;
    assert!(!rest.is_resting());
    assert_eq!(group.0.lock().asked, ["stop", "go on", "stop", "go on"]);
}

#[tokio::test(start_paused = true)]
async fn a_liveness_check_and_a_rest_do_not_meet() {
    let (group, rest) = running();
    let check = rest.check(DAEMON).unwrap();
    seconds(9).await;
    assert!(!rest.is_resting(), "it is being checked");
    drop(check);
    seconds(5).await;
    assert!(rest.is_resting());
    assert!(rest.check(DAEMON).is_none(), "nothing is asked of it");
    assert!(rest.check(DAEMON + 1).is_some(), "another process is asked");
    drop(rest.talk(PORT));
    assert!(rest.check(DAEMON).is_some());
    assert_eq!(group.0.lock().asked, ["stop", "go on"]);
}

#[tokio::test(start_paused = true)]
async fn an_end_a_start_and_a_signal_let_the_group_go_on() {
    let (group, rest) = running();
    seconds(5).await;
    // Another process's signal and end are none of its own.
    rest.signalled(DAEMON + 1);
    rest.ended(DAEMON + 1);
    assert!(rest.is_resting());
    rest.signalled(DAEMON);
    assert!(!rest.is_resting());
    seconds(5).await;
    assert!(rest.is_resting());
    // Killed while it rests: the next one starts in a group that runs.
    rest.ended(DAEMON);
    assert!(!rest.is_resting());
    seconds(60).await;
    assert!(!rest.is_resting(), "no daemon runs");
    rest.starting(Some(ENVD_NAME));
    rest.started(ENVD_NAME, DAEMON);
    seconds(5).await;
    assert!(rest.is_resting());
    assert_eq!(
        group.0.lock().asked,
        ["stop", "go on", "stop", "go on", "stop"]
    );
    // A process of another name is no daemon.
    rest.ended(DAEMON);
    rest.started("web", DAEMON);
    seconds(60).await;
    assert!(!rest.is_resting());
}

#[tokio::test(start_paused = true)]
async fn a_guest_without_a_freezer_is_asked_once() {
    let (group, rest) = running();
    group.0.lock().refuses = true;
    seconds(60).await;
    assert!(!rest.is_resting());
    assert_eq!(group.0.lock().asked, ["stop", "go on"]);
    let none = Arc::new(Rest::with(None, PORT, AFTER));
    none.started(ENVD_NAME, DAEMON);
    assert!(none.talk(PORT).is_none());
    Arc::clone(&none).keep().await;
    assert!(!none.is_resting());
}
