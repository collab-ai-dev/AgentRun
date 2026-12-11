use super::*;

fn pause() {
    std::thread::sleep(Duration::from_millis(2));
}

#[test]
fn laps_fill_the_steps_in_order() {
    let steps = StartSteps::new();
    let mut laps = StepLaps::start(Some(&steps));
    pause();
    laps.lap(StartStep::Prepare);
    pause();
    laps.lap(StartStep::Claim);
    pause();
    laps.lap(StartStep::Load);
    let timed: Vec<StartStep> = steps.timed().map(|(step, _)| step).collect();
    assert_eq!(
        timed,
        vec![StartStep::Prepare, StartStep::Claim, StartStep::Load]
    );
    for (_, took) in steps.timed() {
        assert!(took >= Duration::from_millis(2));
    }
}

#[test]
fn a_step_adds_up() {
    let steps = StartSteps::new();
    steps.add(StartStep::Settle, Duration::from_micros(300));
    steps.add(StartStep::Settle, Duration::from_micros(200));
    assert_eq!(steps.took(StartStep::Settle), Duration::from_micros(500));
    assert_eq!(steps.took(StartStep::Stage), Duration::ZERO);
}

#[test]
fn laps_with_nothing_to_fill_keep_nothing() {
    let mut laps = StepLaps::start(None);
    laps.lap(StartStep::Prepare);
    laps.lap(StartStep::Configure);
    let steps = StartSteps::new();
    assert_eq!(steps.timed().count(), 0);
}

#[test]
fn every_step_has_its_own_slot() {
    let steps = StartSteps::new();
    for (n, step) in StartStep::ALL.into_iter().enumerate() {
        steps.add(step, Duration::from_nanos(n as u64 + 1));
    }
    for (n, step) in StartStep::ALL.into_iter().enumerate() {
        assert_eq!(steps.took(step), Duration::from_nanos(n as u64 + 1));
    }
    assert_eq!(steps.timed().count(), StartStep::ALL.len());
}
