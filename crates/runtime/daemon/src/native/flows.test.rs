#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::SandboxId;
use agentrun_net::{HubLook, HubTables, Ipam, TableFill};

use super::{FlowWatch, names};
use crate::native::kernel::HubKernel;
use crate::native::slots::SlotBook;
use crate::native::testkit::{FakeKernel, settings};

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

fn watched(dir: &std::path::Path) -> (FlowWatch, FakeKernel, Arc<dyn HubKernel>, Arc<SlotBook>) {
    let settings = settings(dir, 0, 4, 1);
    let kernel = FakeKernel::default();
    let shared: Arc<dyn HubKernel> = Arc::new(kernel.clone());
    let slots = SlotBook::new(
        settings.names.clone(),
        HubTables::new(settings.hub.clone()),
        Arc::clone(&shared),
        Ipam::new(&settings.ipam).unwrap(),
        settings.slots.clone(),
    )
    .unwrap();
    (FlowWatch::default(), kernel, shared, Arc::new(slots))
}

fn wait_for(mut done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < until, "it did not happen within 10 s");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_first_look_sets_the_base_and_later_ones_count_what_was_refused_since() {
    let dir = tempfile::tempdir().unwrap();
    let (watch, kernel, shared, slots) = watched(dir.path());
    let look = |tcp, datagrams, direct| HubLook {
        refused_tcp: tcp,
        refused_datagrams: datagrams,
        refused_direct: direct,
        ..HubLook::default()
    };
    kernel.state.lock().look = look(1_000, 50, 0);
    watch.look(&shared, &slots);
    assert_eq!(watch.0.lock().refused, Some([1_000, 50, 0]));
    assert!(
        watch.0.lock().told.is_none(),
        "an earlier process told them"
    );
    kernel.state.lock().look = look(1_003, 50, 0);
    watch.look(&shared, &slots);
    let told = watch.0.lock().told;
    assert!(told.is_some());
    // Within the minute nothing is said again; what was refused is counted.
    kernel.state.lock().look = look(1_010, 60, 7);
    watch.look(&shared, &slots);
    assert_eq!(watch.0.lock().told, told);
    assert_eq!(watch.0.lock().refused, Some([1_010, 60, 7]));
    // A look that fails says so once and keeps the base.
    kernel.state.lock().fail_looks = 2;
    watch.look(&shared, &slots);
    watch.look(&shared, &slots);
    assert!(watch.0.lock().failing);
    watch.look(&shared, &slots);
    assert!(!watch.0.lock().failing);
}

#[test]
fn what_workers_sent_to_denied_destinations_is_counted_and_told_once_a_minute() {
    let dir = tempfile::tempdir().unwrap();
    let (watch, kernel, shared, slots) = watched(dir.path());
    let look = |denied_dials| {
        kernel.state.lock().look = HubLook {
            denied_dials,
            ..HubLook::default()
        };
        watch.look(&shared, &slots);
        let watched = watch.0.lock();
        (watched.denied, watched.told_denied)
    };
    assert_eq!(look(Some(0)), (0, None));
    // What was dropped before the first look is told too.
    let (_, told) = look(Some(9));
    assert!(told.is_some());
    assert_eq!(look(Some(12)), (12, told));
    // A look that could not read it keeps the base.
    assert_eq!(look(None), (12, told));
}

#[test]
fn a_tight_table_is_trimmed_to_half_and_not_again_at_once_where_nothing_went() {
    let dir = tempfile::tempdir().unwrap();
    let (watch, kernel, shared, slots) = watched(dir.path());
    let fill = |entries| HubLook {
        fill: TableFill {
            entries,
            maximum: 1_000,
        },
        ..HubLook::default()
    };
    kernel.state.lock().look = fill(700);
    watch.look(&shared, &slots);
    assert!(kernel.state.lock().trims.is_empty());
    kernel.state.lock().look = fill(800);
    kernel.state.lock().trimmed = vec![(1, 300)];
    watch.look(&shared, &slots);
    wait_for(|| !watch.0.lock().trimming);
    assert_eq!(kernel.state.lock().trims, [300]);
    // It fills again: the next look trims again. This one finds nothing.
    kernel.state.lock().trimmed.clear();
    watch.look(&shared, &slots);
    wait_for(|| !watch.0.lock().trimming);
    assert_eq!(kernel.state.lock().trims, [300, 300]);
    watch.look(&shared, &slots);
    assert!(!watch.0.lock().trimming, "it waits");
    assert_eq!(kernel.state.lock().trims.len(), 2);
}

#[test]
fn a_sandbox_is_named_by_its_tap_or_its_zone_and_a_line_names_sixteen() {
    let dir = tempfile::tempdir().unwrap();
    let (_, _, _, slots) = watched(dir.path());
    let deadline = Instant::now() + Duration::from_secs(1);
    let claimed = slots.claim(sandbox(), 1, deadline).unwrap();
    let zone = claimed.generation.zone.get();
    assert_eq!(
        slots.holders_of(&[claimed.tap.to_string()], &[]),
        [sandbox()]
    );
    assert_eq!(slots.holders_of(&[], &[zone]), [sandbox()]);
    assert!(
        slots
            .holders_of(&["other".to_owned()], &[zone + 1])
            .is_empty()
    );
    assert_eq!(names(&[sandbox()]), sandbox().to_string());
    let many = names(&vec![sandbox(); 20]);
    assert_eq!(many.matches("ar1-").count(), 16);
    assert!(many.ends_with("and 4 more"), "{many}");
}
