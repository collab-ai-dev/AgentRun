use agentrun_scheduling::NodeErrorCode;

use super::*;

/// The times of a create nobody counts, so that no other test's counters move.
fn times() -> CreateTimes {
    CreateTimes::of_a_build()
}

#[tokio::test(start_paused = true)]
async fn the_steps_of_a_create_add_up_to_the_whole() {
    let mut times = times();
    let steps = [
        (CreateStep::Resolve, 3),
        (CreateStep::Prepare, 1),
        (CreateStep::Take, 250),
        // Come back to.
        (CreateStep::Prepare, 2),
        (CreateStep::Quota, 5),
        (CreateStep::Place, 1_200),
        (CreateStep::Answer, 4),
    ];
    for (step, ms) in steps {
        times.enter(step);
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }
    times.border(Instant::now());
    let of = |step: CreateStep| times.spent[step.index()].as_millis();
    assert_eq!(of(CreateStep::Prepare), 3);
    assert_eq!(of(CreateStep::Take), 250);
    let sum: Duration = times.spent.iter().sum();
    assert_eq!(sum, times.began.elapsed());
}

#[tokio::test]
async fn a_placement_that_failed_is_counted_by_its_reason_and_any_other_refusal_by_its_answer() {
    let failed = |class| Reason::Failed {
        class,
        code: NodeErrorCode::VmmFailed,
    };
    for (why, end) in [
        (Reason::QueueFull, CreateEnd::QueueFull),
        (Reason::QuotaExceeded, CreateEnd::Quota),
        (Reason::rejected("no size"), CreateEnd::Invalid),
        (
            Reason::Unplaced(Unplaced::NoCapacity),
            CreateEnd::NoCapacity,
        ),
        (
            Reason::Unplaced(Unplaced::HostFaults),
            CreateEnd::HostFaults,
        ),
        (failed(FailureClass::HostFault), CreateEnd::HostFaults),
        (failed(FailureClass::GuestFault), CreateEnd::GuestFault),
        (failed(FailureClass::Ambiguous), CreateEnd::Ambiguous),
        (Reason::DeadlineExceeded, CreateEnd::Deadline),
        (Reason::Cancelled, CreateEnd::Cancelled),
    ] {
        let mut times = times();
        times.not_placed(&why);
        assert_eq!(times.placement, Some(end), "{why:?}");
    }

    let refused = |code| end_of(&ApiError::refused(code, "no"));
    assert_eq!(refused(PublicCode::InvalidRequest), CreateEnd::Invalid);
    assert_eq!(refused(PublicCode::NotFound), CreateEnd::Denied);
    assert_eq!(
        refused(PublicCode::SnapshotNotReady),
        CreateEnd::NotRestorable
    );
    assert_eq!(refused(PublicCode::QuotaExceeded), CreateEnd::Quota);
    // Of one code, the status tells the tenant's own bound from the cell's room.
    assert_eq!(
        refused(PublicCode::CapacityUnavailable),
        CreateEnd::NoCapacity
    );
    let queue = ApiError::refused_when(
        PublicCode::CapacityUnavailable,
        agentrun_error::Condition::TenantQueueFull,
        "full",
    );
    assert_eq!(end_of(&queue), CreateEnd::QueueFull);
    assert_eq!(refused(PublicCode::Internal), CreateEnd::Internal);
}
