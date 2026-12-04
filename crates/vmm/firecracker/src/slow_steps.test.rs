use super::*;

fn subject() -> StepSubject {
    StepSubject {
        backend_id: "fc-0000000000000001-1".into(),
        pid: u32::MAX,
        leaf: "/nonexistent/leaf".into(),
        log: "/nonexistent/vmm.log".into(),
    }
}

fn count(step: Step, result: StepRead) -> u64 {
    METRICS
        .slow_restore_steps_total
        .get(SlowStepLabels { step, result })
}

#[test]
fn a_step_that_answers_in_time_leaves_no_trace() {
    let steps = SlowSteps::new();
    let watch = steps.watch(Step::SnapshotLoad, subject());
    assert_eq!(steps.watched(), 1);
    drop(watch);
    assert_eq!(steps.watched(), 0);
    assert_eq!(
        steps.pass(Instant::now() + LATE_AFTER * 2),
        (vec![], vec![])
    );
}

#[test]
fn a_late_step_is_read_once() {
    let steps = SlowSteps::new();
    let before = count(Step::MemoryLayers, StepRead::Read);
    let _watch = steps.watch(Step::MemoryLayers, subject());
    assert_eq!(steps.pass(Instant::now()), (vec![], vec![]));
    let late = Instant::now() + LATE_AFTER + Duration::from_millis(10);
    assert_eq!(steps.pass(late), (vec![Step::MemoryLayers], vec![]));
    assert_eq!(steps.pass(late), (vec![], vec![]));
    assert!(count(Step::MemoryLayers, StepRead::Read) > before);
}

#[test]
fn past_16_reads_in_the_window_a_late_step_is_only_counted() {
    let steps = SlowSteps::new();
    let watches: Vec<_> = (0..READS_PER_WINDOW + 2)
        .map(|_| steps.watch(Step::SnapshotLoad, subject()))
        .collect();
    let late = Instant::now() + LATE_AFTER + Duration::from_millis(10);
    let (read, counted) = steps.pass(late);
    assert_eq!(read.len(), READS_PER_WINDOW);
    assert_eq!(counted.len(), 2);
    drop(watches);
    // A minute later the window has room again.
    let _again = steps.watch(Step::SnapshotLoad, subject());
    let (read, _) = steps.pass(late + READ_WINDOW + LATE_AFTER);
    assert_eq!(read.len(), 1);
}
