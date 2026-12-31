use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::OperationId;

use super::Counterparts;
use crate::testing::sandbox;

const LONG: Duration = Duration::from_secs(60);

#[test]
fn a_wait_ends_with_the_last_that_is_told() {
    let counterparts = Arc::new(Counterparts::default());
    let id = sandbox();
    assert!(
        counterparts.wait(&id, Instant::now(), &|| false),
        "nobody is told"
    );
    counterparts.begins(id);
    counterparts.begins(id);
    counterparts.ends(&id);
    let waiting = {
        let counterparts = Arc::clone(&counterparts);
        std::thread::spawn(move || counterparts.wait(&id, Instant::now() + LONG, &|| false))
    };
    std::thread::sleep(Duration::from_millis(50));
    assert!(!waiting.is_finished(), "one is told still");
    counterparts.ends(&id);
    assert!(waiting.join().unwrap());
}

#[test]
fn a_wait_ends_at_its_time_and_when_it_is_cut() {
    let counterparts = Counterparts::default();
    let id = sandbox();
    counterparts.begins(id);
    let began = Instant::now();
    assert!(!counterparts.wait(&id, began + Duration::from_millis(50), &|| false));
    assert!(began.elapsed() >= Duration::from_millis(50));
    assert!(!counterparts.wait(&id, Instant::now() + LONG, &|| true));
    assert!(began.elapsed() < LONG / 2);
    assert!(
        counterparts.wait(&sandbox(), Instant::now(), &|| false),
        "another sandbox"
    );
}

#[test]
fn what_a_guest_is_owed_is_taken_once() {
    let counterparts = Counterparts::default();
    let (id, operation) = (sandbox(), OperationId::new_create());
    assert_eq!(counterparts.take_owed(&id), None);
    counterparts.owe(id, operation);
    assert_eq!(counterparts.take_owed(&id), Some(operation));
    assert_eq!(counterparts.take_owed(&id), None);
}
