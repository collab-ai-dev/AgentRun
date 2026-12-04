use super::*;

#[test]
fn a_spawn_gives_its_slots_numbers_from_3_and_bounds_its_table() {
    let plan = DescriptorPlan::new(&[36, 37, 40], 1024).unwrap();
    assert_eq!(plan.moves, [(36, 3), (37, 4), (40, 5)]);
    assert_eq!(plan.bound, 41);
    assert_eq!(plan.nofile, 2048);
    let none = DescriptorPlan::new(&[], 1024).unwrap();
    assert!(none.moves.is_empty());
    assert_eq!(none.bound, SHARED_DEVNULL_FD + 1);
}

#[test]
fn more_than_32_descriptors_or_a_number_outside_the_block_is_refused() {
    let slots: Vec<i32> = (36..69).collect();
    assert_eq!(slots.len(), 33);
    assert!(DescriptorPlan::new(&slots, 1024).is_err());
    assert!(DescriptorPlan::new(&slots[..32], 1024).is_ok());
    assert!(DescriptorPlan::new(&[5], 1024).is_err());
    assert_eq!(MAX_GIVEN, 32);
}

#[test]
fn the_limit_is_the_connections_plus_1024() {
    assert_eq!(nofile_limit(1024), 2048);
    assert_eq!(nofile_limit(0), 1024);
    assert_eq!(nofile_limit(u64::MAX), u64::MAX);
}

#[test]
fn slots_are_leased_and_given_back() {
    let block = SpawnSlots::new(2);
    assert_eq!(block.total(), 4);
    let soon = Instant::now() + Duration::from_millis(20);
    let first = block.lease(3, soon).unwrap();
    assert_eq!(first.slots(), [36, 37, 38]);
    let error = block.lease(2, soon).unwrap_err();
    assert_eq!(error.disposition(), agentrun_error::Disposition::NotApplied);
    assert!(block.lease(5, soon).is_err());
    drop(first);
    let again = block.lease(4, soon).unwrap();
    assert_eq!(again.slots(), [36, 37, 38, 39]);
}

#[test]
fn a_spawn_that_finds_too_few_idle_slots_waits_for_one() {
    let block = std::sync::Arc::new(SpawnSlots::new(1));
    let held = block.lease(2, Instant::now()).unwrap();
    let waiter = {
        let block = std::sync::Arc::clone(&block);
        std::thread::spawn(move || {
            block
                .lease(1, Instant::now() + Duration::from_secs(10))
                .map(|lease| lease.slots().to_vec())
        })
    };
    std::thread::sleep(Duration::from_millis(20));
    drop(held);
    assert_eq!(waiter.join().unwrap().unwrap().len(), 1);
}
