use std::time::Duration;

use super::Phases;
use crate::metrics::PublicationPhase;

#[test]
fn the_phases_of_a_step_make_up_its_time() {
    let mut phases = Phases::begin();
    std::thread::sleep(Duration::from_millis(3));
    phases.ended(PublicationPhase::Plan);
    phases.ended(PublicationPhase::Objects);
    std::thread::sleep(Duration::from_millis(2));
    phases.ended(PublicationPhase::Root);
    let sum: Duration = phases.took.iter().map(|(_, took)| *took).sum();
    assert_eq!(sum, phases.last - phases.began);
    assert_eq!(phases.total_ms(), sum.as_millis() as u64);
    let text = phases.to_string();
    let named: Vec<&str> = text
        .split(", ")
        .map(|phase| phase.split(' ').next().unwrap())
        .collect();
    assert_eq!(named, ["plan", "objects", "root"], "{text}");
}
